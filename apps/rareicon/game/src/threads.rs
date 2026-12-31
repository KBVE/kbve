//! Handing the browser's spare cores to `bevy_tasker`; a no-op on every other
//! build, where `bevy_tasker::spawn` falls back without a pool.
//!
//! This does not parallelise systems: Bevy compiles its schedule single-threaded
//! on wasm32. Only work explicitly spawned into `bevy_tasker` moves off the frame.

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod pool {
    use wasm_bindgen::prelude::*;

    // The URLs are content-hashed and only the page has read `build.json`; see
    // `web/astro/src/pages/play.astro`. `console` rather than `tracing`
    // because this runs before `LogPlugin` exists.
    #[wasm_bindgen(inline_js = r#"
        export function rareicon_worker_url() {
            return globalThis.__rareicon_worker || "";
        }

        export function rareicon_bundle_url() {
            return globalThis.__rareicon_bundle || "";
        }

        export function rareicon_note(message) {
            console.log(message);
        }

        export function rareicon_warn(message) {
            console.warn(message);
        }
    "#)]
    extern "C" {
        fn rareicon_worker_url() -> String;
        fn rareicon_bundle_url() -> String;
        fn rareicon_note(message: &str);
        fn rareicon_warn(message: &str);
    }

    /// A worker reaches its queue from `worker.js` rather than from here, because
    /// wasm-bindgen does not run this module's start section on a thread that
    /// instantiated against an existing shared memory -- so on this runtime
    /// `main` never runs on a worker and this never answers yes.
    ///
    /// Kept because the guard is what stops a runtime that *does* run it from
    /// building fifteen more copies of the game, and entering the queue twice is
    /// refused on the other side.
    pub fn parked_as_worker() -> bool {
        // The game's own worker is a worker too, and the one that was handed
        // the canvas; it runs the game rather than joining the pool.
        if !bevy_tasker::is_worker() || crate::offscreen::handed().is_some() {
            return false;
        }
        // Returns without blocking; `Atomics.waitAsync` wakes it on spawn.
        bevy_tasker::worker_entry_point();
        true
    }

    pub fn start() {
        let worker = rareicon_worker_url();
        let bundle = rareicon_bundle_url();
        if worker.is_empty() || bundle.is_empty() {
            rareicon_warn(
                "rareicon: the page did not name the worker and glue URLs, so no \
                 workers were started. The game still runs; work handed to \
                 bevy_tasker stays on the frame.",
            );
            return;
        }

        // `bevy_tasker` logs why it started none (usually no cross-origin isolation).
        let started = bevy_tasker::start_workers(&worker, &bundle, None);
        super::STARTED.store(started, core::sync::atomic::Ordering::Relaxed);
        if started > 0 {
            rareicon_note(&format!("rareicon: {started} worker(s) up"));
        }
    }
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
mod pool {
    pub fn parked_as_worker() -> bool {
        false
    }

    /// Native `bevy_tasker` has its own pool; wasm without atomics cannot have one.
    pub fn start() {}
}

pub use pool::{parked_as_worker, start};

#[cfg_attr(not(feature = "host"), allow(dead_code))]
static STARTED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// How many workers [`start`] asked for: none on a build or a page that cannot
/// have them, and on every native build, whose pool is its own.
#[cfg_attr(not(feature = "host"), allow(dead_code))]
pub fn started() -> usize {
    STARTED.load(core::sync::atomic::Ordering::Relaxed)
}
