globalThis.report = (label, onWorker) => postMessage([label, onWorker]);
self.onmessage = async ({data: {bundle, module, memory}}) => {
    const wasm = await import(bundle);
    await wasm.default({module_or_path: module, memory});
    wasm.worker_entry_point();
    self.onmessage = ({data}) => {
        if (data === 'owner') wasm.owner_probe();
        else if (data === 'wake') wasm.wake_owner();
        else throw new Error('unexpected command');
    };
    postMessage('ready');
};
