# bevy_tasker

Cross-platform async task spawning for Bevy. One API across desktop and WASM (with or without atomics) so game code stays target-agnostic.

## Why

Bevy ships its own task pools, but they assume desktop threading semantics that don't translate cleanly to single-threaded or atomics-WASM browser builds. `bevy_tasker` papers over the difference:

- **Desktop** → crossbeam-channel thread pool sized to [`std::thread::available_parallelism`].
- **WASM (no atomics)** → browser microtask queue (`queueMicrotask`); single-threaded but cooperative.
- **WASM (atomics)** → web worker pool (`Send` futures dispatch via shared work queue) + `Atomics.waitAsync`-pinned `!Send` futures.

On desktop, [`spawn_local`] now requires a `Send` future and output, like [`spawn`]. Keep thread-bound desktop work on a local executor. Returns an [`async_task::Task`] you can `await`, drop, or `cancel`.

## Quick start

```rust,ignore
use bevy_tasker::{spawn, spawn_local};

// Send future — pool / web worker
let send_task = spawn(async {
    fetch_remote().await
});

// !Send future — stays on the spawning thread
let local_task = spawn_local(async {
    let cached = std::rc::Rc::new(state);
    cached.compute().await
});

# async fn _example() {
let result = send_task.await;
#[cfg(target_arch = "wasm32")]
let local_result = local_task.await;
# }
```

## Surface

| Item                                       | Purpose                                                                           |
| ------------------------------------------ | --------------------------------------------------------------------------------- |
| [`spawn`]                                  | Spawn a `Send + 'static` future. Output requires `Send + 'static`.                |
| [`spawn_local`]                            | Owner-thread execution on WASM. Desktop requires Send. |
| [`worker_count`] (WASM atomics only)       | Reports worker entries since startup                                   |
| [`worker_entry_point`] (WASM atomics only) | JS-side entry point for spawned web workers                                       |

## Platform matrix

| Target            | `spawn()`                             | `spawn_local()`                                         |
| ----------------- | ------------------------------------- | ------------------------------------------------------- |
| Desktop           | Thread pool (crossbeam)               | Same pool, Send future and output required                  |
| WASM (no atomics) | Microtask queue                       | Microtask queue (Send is trivially satisfied)           |
| WASM (atomics)    | Web worker pool via shared work queue | Owning thread via `LocalRunnable` + `Atomics.waitAsync` |

## Feature flags

This crate has no Cargo features. Behavior is selected purely by `target_arch` + `target_feature` so consumers don't have to choose. The crate's `Cargo.toml` re-exports the `bevy` feature only when downstream `bevy_*` integration is needed, but `bevy_tasker` itself has no Bevy hard dep.

## License

MIT

[`spawn`]: https://docs.rs/bevy_tasker/latest/bevy_tasker/fn.spawn.html
[`spawn_local`]: https://docs.rs/bevy_tasker/latest/bevy_tasker/fn.spawn_local.html
[`worker_count`]: https://docs.rs/bevy_tasker/latest/bevy_tasker/fn.worker_count.html
[`worker_entry_point`]: https://docs.rs/bevy_tasker/latest/bevy_tasker/fn.worker_entry_point.html

## Threaded WebAssembly

Install the pinned compiler with `rustup toolchain install nightly-2026-10-01 --profile minimal --component rust-src`.
Run `moon run bevy_tasker:check-threaded` to compile the shared queues and notifications.
The separate `check-wasm` task covers single-threaded builds.

When a worker started by `start_workers` emits an error or messageerror,
new calls to `spawn` and `spawn_quick` use the caller's event loop for the
rest of that module's lifetime. The entry counter cannot detect silent
termination. Previously queued jobs may remain pending. They are never
replayed automatically because work may have had side effects. Applications
that terminate workers themselves must also dispose of the pool and bound
how long they await outstanding tasks.

### Browser smoke test

Use the same nightly toolchain as the threaded check. Match the
`wasm-bindgen-cli` version to the `wasm-bindgen` entry in the workspace
`Cargo.lock`. Check the versions with `wasm-bindgen --version` and
`cargo tree --locked -p bevy_tasker --depth 1 --target wasm32-unknown-unknown`.
From this crate run `sh tests/browser/build.sh`. Serve the printed
directory on localhost with these response headers.

```http
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

In a browser with Atomics.waitAsync, load each URL below. Each page prints
PASS and the scenario name when the normal and quick jobs run on the expected
thread and a pending local future resumes on its owner.

- `/?normal` starts one worker and wakes the local future from it.
- `/?two` starts two workers in order. The first runs ordinary jobs. Either
  worker can run quick jobs. The second wakes a pending local future on
  the first, and the test checks that the future resumes on its owner.
- `/?fallback` disables waitAsync before startup.
- `/?error` and `/?messageerror` terminate the worker after entry and dispatch
  the corresponding event before submitting new work.
