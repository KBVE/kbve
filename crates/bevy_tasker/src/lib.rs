//! # bevy_tasker
//!
//! Cross-platform async task spawning for Bevy.
//!
//! - **WASM** (no atomics): tasks run via the browser microtask queue
//!   (`queueMicrotask`).
//! - **WASM** (with atomics): [`spawn`] dispatches `Send` futures to
//!   web workers via a shared work queue; [`spawn_local`] pins `!Send`
//!   futures to the spawning thread via `Atomics.waitAsync`. The pool is
//!   not implicit: call [`start_workers`] once before the app starts, or
//!   `spawn` uses the current thread’s microtask queue until a worker enters.
//! - **Desktop**: tasks run on a thread pool sized to
//!   [`std::thread::available_parallelism`], wired through crossbeam
//!   channels.
//!
//! All paths return an [`async_task::Task`], so calling code is
//! identical across targets — `await` it, call `.detach()`, or
//! `.cancel()` it.
//!
//! ## Quick start
//!
//! ```rust,ignore
//! use bevy_tasker::spawn;
//!
//! let task = spawn(async {
//!     // any Send + 'static future
//!     42
//! });
//!
//! // later, in async context:
//! // let result = task.await;
//! ```
//!
//! For futures that aren't `Send` (e.g. ones holding `Rc` or
//! `RefCell`), use [`spawn_local`].

#![cfg_attr(
    all(target_arch = "wasm32", target_feature = "atomics"),
    feature(stdarch_wasm_atomic_wait)
)]

extern crate alloc;

// Shared workers favor quick jobs, but a continuously replenished quick
// queue must leave room for ordinary jobs even on a single-core machine.
#[cfg(any(not(target_arch = "wasm32"), target_feature = "atomics"))]
#[derive(Default)]
struct Priority {
    quick_streak: u8,
}

#[cfg(any(not(target_arch = "wasm32"), target_feature = "atomics"))]
impl Priority {
    const BURST: u8 = 8;

    fn next<T>(
        &mut self,
        quick: impl FnOnce() -> Option<T>,
        normal: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        if self.quick_streak >= Self::BURST {
            self.quick_streak = 0;
            if let Some(job) = normal() {
                return Some(job);
            }
            return quick().inspect(|_| self.quick_streak = 1);
        }
        if let Some(job) = quick() {
            self.quick_streak += 1;
            return Some(job);
        }
        self.quick_streak = 0;
        normal()
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod bootstrap;
#[cfg(target_arch = "wasm32")]
mod job;
#[cfg(target_arch = "wasm32")]
mod queue;
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod worker;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

use async_task::Task;
use core::future::Future;

/// The handle [`spawn`] and [`spawn_local`] hand back.
///
/// Re-exported because a caller has to be able to name it. Holding one in a
/// struct -- a map of work in flight, which is the ordinary way to use this --
/// means writing the type down, and without this that meant depending on
/// `async_task` directly and pinning it in step with this crate by hand.
pub use async_task::Task as SpawnedTask;

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub use bootstrap::{can_park, default_worker_count, is_worker, start_workers};
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub use worker::{counters, worker_count, worker_entry_point};

/// Spawn a `Send + 'static` future on the runtime's executor.
///
/// # Returns
///
/// An [`async_task::Task`] handle. Await it to retrieve the future's
/// output, call `.detach()` to keep it running, or call `.cancel()` to abort.
/// Dropping the handle cancels the task.
///
/// # Platform behavior
///
/// - **Desktop** — runs on a shared thread pool sized to
///   [`std::thread::available_parallelism`]. Tasks may execute on any
///   pool thread.
/// - **WASM + atomics** — dispatched to a web worker via the shared
///   work queue.
/// - **WASM (no atomics)** — single-threaded; runs on the current
///   thread's microtask queue (`queueMicrotask`).
pub fn spawn<F>(future: F) -> Task<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    #[cfg(target_arch = "wasm32")]
    {
        #[cfg(target_feature = "atomics")]
        {
            // No worker has parked on the queue, so nothing would ever run what
            // is pushed to it. That is not a hypothetical: a page without
            // cross-origin isolation starts no workers at all, and a build made
            // for threads still runs there -- it simply has no pool. Queuing to
            // an empty pool there is a game that loads forever, which is worse
            // than one that never threaded in the first place.
            //
            // So the work goes to this thread's microtask queue instead, which
            // is exactly what a build without atomics does with it. Slower, and
            // it finishes.
            //
            // Checked per spawn rather than once: the pool fills asynchronously
            // after `start_workers`, so early work takes this path and later
            // work takes the queue.
            if worker::worker_count() == 0 {
                let schedule = |runnable| queue::enqueue(job::Job::Send(runnable));
                let (runnable, task) = async_task::spawn(future, schedule);
                runnable.schedule();
                return task;
            }

            let schedule = |runnable| worker::push_work(runnable);
            let (runnable, task) = async_task::spawn(future, schedule);
            runnable.schedule();
            task
        }

        #[cfg(not(target_feature = "atomics"))]
        {
            // Single-threaded WASM — run on current thread's microtask queue.
            let schedule = |runnable| queue::enqueue(job::Job::Send(runnable));
            let (runnable, task) = async_task::spawn(future, schedule);
            runnable.schedule();
            task
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        desktop::spawn(future)
    }
}

/// [`spawn`] for work something is waiting on: a few milliseconds that a tick
/// or a frame wants back. Shared workers check the ordinary queue after
/// eight quick polls so that sustained quick traffic cannot starve it.
/// A running job is never preempted.
/// Long work on this lane takes away what it is for; send that to [`spawn`].
///
/// # Platform behavior
///
/// - **Desktop** — pools with four or more cores reserve one or two workers
///   for this lane.
/// - **WASM + atomics** — the second worker takes only quick work.
///   With no worker yet, use the microtask queue,
///   as [`spawn`].
/// - **WASM (no atomics)** — as [`spawn`]: there is one thread.
pub fn spawn_quick<F>(future: F) -> Task<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    #[cfg(target_arch = "wasm32")]
    {
        #[cfg(target_feature = "atomics")]
        {
            if worker::worker_count() == 0 {
                let schedule = |runnable| queue::enqueue(job::Job::Send(runnable));
                let (runnable, task) = async_task::spawn(future, schedule);
                runnable.schedule();
                return task;
            }

            let schedule = |runnable| worker::push_quick(runnable);
            let (runnable, task) = async_task::spawn(future, schedule);
            runnable.schedule();
            task
        }

        #[cfg(not(target_feature = "atomics"))]
        {
            spawn(future)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        desktop::spawn_quick(future)
    }
}

/// Spawn a `!Send` future pinned to the calling thread.
///
/// Use when the future captures non-`Send` state (`Rc`, `RefCell`,
/// `*const T`, etc.) but still needs to interoperate with the runtime.
///
/// # Returns
///
/// An [`async_task::Task`] handle. The output type only requires
/// `'static` — no `Send` bound on the output either.
///
/// # Platform behavior
///
/// - **Desktop** — runs on the same thread pool as [`spawn`]. The pool
///   threads have no thread-local state the future could depend on so
///   this is effectively `spawn` minus the `Send` bound.
/// - **WASM + atomics** — uses `LocalRunnable` + `Atomics.waitAsync`
///   so the future executes on its owning thread while still allowing
///   cross-thread waking.
/// - **WASM (no atomics)** — single-threaded; identical to [`spawn`]
///   since `Send` is trivially satisfied.
///
/// # Safety
///
/// Internally calls `async_task::spawn_unchecked`. The unsafety is
/// upheld by each platform's scheduler:
///
/// - the desktop pool has no thread-affinity requirements,
/// - the WASM `LocalRunnable` pins to the owning thread,
/// - single-threaded WASM has only one thread.
pub fn spawn_local<F>(future: F) -> Task<F::Output>
where
    F: Future + 'static,
    F::Output: 'static,
{
    #[cfg(target_arch = "wasm32")]
    {
        #[cfg(target_feature = "atomics")]
        {
            use alloc::sync::Arc;
            use job::{Job, LocalRunnable};

            let local_runnable = LocalRunnable::new();

            let schedule = {
                let lr = local_runnable.clone();
                move |runnable| lr.schedule(runnable)
            };

            // SAFETY: LocalRunnable ensures the runnable only executes on the
            // owning thread.
            let (runnable, task) = unsafe { async_task::spawn_unchecked(future, schedule) };
            runnable.schedule();
            queue::enqueue(Job::Local(Arc::downgrade(&local_runnable)));
            task
        }

        #[cfg(not(target_feature = "atomics"))]
        {
            // Single-threaded WASM — no threading concerns, treat as send.
            let schedule = |runnable| queue::enqueue(job::Job::Send(runnable));

            // SAFETY: single-threaded — Send bound is trivially satisfied.
            let (runnable, task) = unsafe { async_task::spawn_unchecked(future, schedule) };
            runnable.schedule();
            task
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        desktop::spawn_local(future)
    }
}
