//! Web Worker spawning and shared work queue for WASM+atomics.
//!
//! Workers are spawned from JS and call `worker_entry_point()` to start
//! polling the shared work queue. The main thread (or any thread) pushes
//! runnables to the shared queue and wakes a sleeping worker via
//! `memory.atomic.notify`.

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod wasm_threads {
    use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
    use std::sync::OnceLock;

    use async_task::Runnable;
    use crossbeam_queue::SegQueue;
    use wasm_bindgen::prelude::*;

    /// Shared work queue state — lives in a static, accessible from all threads.
    struct SharedQueue {
        /// Notification flag — workers wait on this via Atomics.waitAsync.
        notify: AtomicI32,
        /// The quick lane's, which the worker kept for quick work waits on
        /// alone: woken by long work it would not take, it would sleep again
        /// on a notify that was meant for somebody else.
        quick_notify: AtomicI32,
        /// Worker entries since startup. A terminated worker cannot decrement this.
        worker_count: AtomicUsize,
        /// Runnables pushed, popped and polled. Three counters rather than
        /// one because they fail apart: work that is queued and never popped is
        /// a pool that is not waking, work popped and never finished is a job
        /// that trapped, and neither looks like the other from outside.
        pushed: AtomicUsize,
        popped: AtomicUsize,
        finished: AtomicUsize,
    }

    static SHARED: SharedQueue = SharedQueue {
        notify: AtomicI32::new(0),
        quick_notify: AtomicI32::new(0),
        worker_count: AtomicUsize::new(0),
        pushed: AtomicUsize::new(0),
        popped: AtomicUsize::new(0),
        finished: AtomicUsize::new(0),
    };

    /// The work itself.
    ///
    /// `SegQueue` rather than a `Vec` behind a spin-lock, for two reasons that
    /// both land on the frame. A producer is usually the main thread inside
    /// `Update`, and a lock it has to wait for is a lock fifteen workers can
    /// make it wait for -- lock-free, it never waits. And a `Vec` is popped
    /// from the end, so the queue ran newest-first and the oldest chunk of a
    /// burst was served last; this is FIFO, which is the order the work was
    /// asked for in.
    ///
    /// Behind a `OnceLock` because `SegQueue::new` is not a const fn.
    static WORK: OnceLock<SegQueue<Runnable>> = OnceLock::new();

    fn work() -> &'static SegQueue<Runnable> {
        WORK.get_or_init(SegQueue::new)
    }

    /// Work something is waiting on, taken before [`WORK`] by every worker.
    static QUICK: OnceLock<SegQueue<Runnable>> = OnceLock::new();

    fn quick() -> &'static SegQueue<Runnable> {
        QUICK.get_or_init(SegQueue::new)
    }

    /// Which entered worker takes quick work alone: the second, so a pool of
    /// one still runs everything, and the browser's few threads keep one
    /// that a long layout can never hold.
    const QUICK_ONLY: usize = 1;

    fn wake(word: &AtomicI32) {
        word.fetch_add(1, Ordering::Release);
        unsafe {
            core::arch::wasm32::memory_atomic_notify(word.as_ptr(), 1);
        }
    }

    /// Push a runnable to the shared work queue and wake one sleeping worker.
    pub(crate) fn push_work(runnable: Runnable) {
        work().push(runnable);

        SHARED.pushed.fetch_add(1, Ordering::Relaxed);
        wake(&SHARED.notify);
    }

    /// Push a runnable to the quick lane, waking the worker kept for it and
    /// one other, whichever is free first.
    pub(crate) fn push_quick(runnable: Runnable) {
        quick().push(runnable);

        SHARED.pushed.fetch_add(1, Ordering::Relaxed);
        wake(&SHARED.quick_notify);
        wake(&SHARED.notify);
    }

    /// Try to pop a runnable, the quick lane first; from it alone for the
    /// worker kept for it.
    fn pop_work(only_quick: bool, priority: &mut crate::Priority) -> Option<Runnable> {
        let runnable = match only_quick {
            true => quick().pop(),
            false => priority.next(|| quick().pop(), || work().pop()),
        };
        if runnable.is_some() {
            SHARED.popped.fetch_add(1, Ordering::Relaxed);
        }
        runnable
    }

    // Whether this thread already parked on the queue.
    //
    // The call comes from JavaScript, and it used to come from the module's
    // start section as well on any runtime where that ran on a worker. Entering
    // twice would leave one thread with two polling loops racing for the same
    // runnables, so the second call is refused rather than the caller having to
    // know which runtime it is on.
    std::thread_local! {
        static ENTERED: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
    }

    /// Entry point called by each web worker after instantiating the WASM module.
    /// Sets up a polling loop using Atomics.waitAsync to sleep until notified.
    ///
    /// **This has to be called explicitly.** wasm-bindgen does not run the
    /// module's start section on a thread that instantiated against an existing
    /// shared memory, so a worker that only awaits `init` is a worker that never
    /// reaches the queue -- it sits there costing a thread and taking no work,
    /// and the only symptom is that nothing spawned ever finishes.
    #[wasm_bindgen]
    pub fn worker_entry_point() {
        if !crate::can_park() || ENTERED.with(|entered| entered.replace(true)) {
            return;
        }

        let entered = SHARED.worker_count.fetch_add(1, Ordering::Relaxed);

        poll_shared_queue(entered == QUICK_ONLY);
    }

    /// Poll the shared queue for work items and set up async wait for more.
    fn poll_shared_queue(only_quick: bool) {
        let word = match only_quick {
            true => &SHARED.quick_notify,
            false => &SHARED.notify,
        };
        // Read before the last pop finds the queue empty, not after: work
        // pushed in between bumps the word past this, so the wait returns at
        // once. Read after, the wait was on the bumped value and that work sat
        // until something else was pushed -- forever, if nothing was.
        let mut priority = crate::Priority::default();
        let current = loop {
            let current = word.load(Ordering::Acquire);
            match pop_work(only_quick, &mut priority) {
                Some(runnable) => {
                    runnable.run();
                    SHARED.finished.fetch_add(1, Ordering::Relaxed);
                }
                None => break current,
            }
        };

        let mem = wasm_bindgen::memory().unchecked_into::<js_sys::WebAssembly::Memory>();
        let array = js_sys::Int32Array::new(&mem.buffer());
        let index = word.as_ptr() as u32 / 4;

        let result = atomics_wait_async(&array, index, current);

        if wait_result_async(&result) {
            let continuation = Closure::new(move |_: JsValue| {
                poll_shared_queue(only_quick);
            });
            let _ = wait_result_value(&result).then(&continuation);
            continuation.forget();
        } else {
            // Already notified (work arrived between pop and wait) — poll again immediately.
            let continuation = Closure::once(move |_: JsValue| {
                poll_shared_queue(only_quick);
            });
            queue_microtask(&continuation);
            continuation.forget();
        }
    }

    /// Returns the number of workers that entered the queue since startup.
    #[wasm_bindgen]
    pub fn worker_count() -> usize {
        SHARED.worker_count.load(Ordering::Relaxed)
    }

    /// Counts pushes, pops and returned polls. A pending future can be polled many times.
    ///
    /// Read from any thread; they live in the shared memory every thread
    /// instantiated against, which is also the thing they are here to prove.
    pub fn counters() -> (usize, usize, usize) {
        (
            SHARED.pushed.load(Ordering::Relaxed),
            SHARED.popped.load(Ordering::Relaxed),
            SHARED.finished.load(Ordering::Relaxed),
        )
    }

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = queueMicrotask)]
        fn queue_microtask(closure: &Closure<dyn FnMut(JsValue)>);
    }

    #[wasm_bindgen(inline_js = r#"
        export function atomics_wait_async(buf, index, value) {
            return Atomics.waitAsync(buf, index, value);
        }
        export function wait_result_async(result) {
            return result.async;
        }
        export function wait_result_value(result) {
            return result.value;
        }
    "#)]
    extern "C" {
        fn atomics_wait_async(buf: &js_sys::Int32Array, index: u32, value: i32) -> JsValue;
        fn wait_result_async(result: &JsValue) -> bool;
        fn wait_result_value(result: &JsValue) -> js_sys::Promise;
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub(crate) use wasm_threads::{push_quick, push_work};

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub use wasm_threads::counters;
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub use wasm_threads::worker_count;
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub use wasm_threads::worker_entry_point;
