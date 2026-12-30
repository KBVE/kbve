import { expect, it } from 'vitest';
import { orWorkerFailure } from './worker-failure';

it('rejects at once when the script cannot load, and not after the work is done', async () => {
	const worker = new EventTarget();
	const waiting = orWorkerFailure(worker, 'db-worker', new Promise(() => {}));
	worker.dispatchEvent(new Event('error'));
	await expect(waiting).rejects.toThrow('db-worker failed to load');

	await expect(
		orWorkerFailure(new EventTarget(), 'ws-worker', Promise.resolve(7)),
	).resolves.toBe(7);
});
