// One worker of the pool behind `bevy_tasker::spawn`.
//
// Copied into each build directory by `wasm.sh`, next to the glue it imports,
// because the page picks a renderer by choosing a directory and a worker has to
// come from the same one -- see `src/threads.rs`.
//
// This file is only ever fetched by a build made with shared memory. The
// ordinary build never starts a worker and never asks for it.
self.onmessage = async (event) => {
    const { bundle, module, memory } = event.data;

    try {
        // The compiled module and the memory come from the page, not from the
        // network: this worker joins the binary that is already running rather
        // than fetching and compiling a second copy of it. Sharing the `memory`
        // is the entire mechanism -- without it these would be two programs
        // that happen to have the same code.
        const wasm = await import(bundle);
        await wasm.default({ module_or_path: module, memory });

        // The entry point is called here, and it has to be: wasm-bindgen does
        // not run the module's start section -- `main`, for a binary -- on a
        // thread that instantiated against an existing shared memory. A worker
        // that only awaits `init` never reaches the queue. It costs a thread,
        // takes no work, and the only symptom is that everything handed to
        // `bevy_tasker::spawn` stays in flight forever: the pool reports its
        // workers, `pushed` climbs, `popped` stays at zero.
        //
        // Entering twice is refused inside `worker_entry_point`, so a runtime
        // that does run the start section here costs nothing.
        wasm.worker_entry_point();
    } catch (error) {
        // A worker that dies quietly leaves the pool one short and the game
        // merely slower, which is the hardest kind of fault to notice later.
        console.error('rareicon: a worker failed to start', error);
    }
};
