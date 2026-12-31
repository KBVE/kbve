// Runs `work` in a one-shot Worker built from its source, so it must not close
// over outer scope; data comes via `arg`, and the result must be cloneable.
export function runOffThread<R, A = undefined>(
	work: (arg: A) => R,
	arg?: A,
): Promise<R> {
	if (typeof Worker === 'undefined') {
		return Promise.resolve().then(() => work(arg as A));
	}
	return new Promise<R>((resolve, reject) => {
		const src =
			'self.onmessage=function(ev){' +
			'try{var f=(' +
			work.toString() +
			');self.postMessage({ok:true,v:f(ev.data)});}' +
			'catch(e){self.postMessage({ok:false,e:(e&&e.message)||String(e)});}' +
			'};';
		const url = URL.createObjectURL(
			new Blob([src], { type: 'application/javascript' }),
		);
		const worker = new Worker(url);
		const cleanup = () => {
			URL.revokeObjectURL(url);
			worker.terminate();
		};
		worker.onmessage = (ev: MessageEvent) => {
			cleanup();
			if (ev.data?.ok) resolve(ev.data.v as R);
			else reject(new Error(ev.data?.e ?? 'offthread error'));
		};
		worker.onerror = (e: ErrorEvent) => {
			cleanup();
			reject(new Error(e.message || 'worker error'));
		};
		worker.postMessage(arg ?? null);
	});
}
