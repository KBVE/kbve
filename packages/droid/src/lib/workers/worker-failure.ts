/** Settles with `work`, or rejects at once when the worker's script cannot load. */
export function orWorkerFailure<T>(
	worker: EventTarget,
	name: string,
	work: Promise<T>,
): Promise<T> {
	return new Promise<T>((resolve, reject) => {
		const failed = () =>
			reject(new Error(`[DROID] ${name} failed to load`));
		worker.addEventListener('error', failed, { once: true });
		work.then(resolve, reject).finally(() =>
			worker.removeEventListener('error', failed),
		);
	});
}
