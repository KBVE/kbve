import { afterEach, describe, expect, it, vi } from 'vitest';
import { kvStore } from '../../store/kv';
import { createStreamSource } from '../createStreamSource';

function make() {
	return createStreamSource<{ id: string }, { id: string }>({
		key: 'ct',
		cacheTtlMs: 60_000,
		fetch: async () => [{ id: 'a' }],
		fetchMeta: async () => ({ total: 1 }),
		normalize: (r) => r,
		id: (i) => i.id,
	});
}

afterEach(() => vi.restoreAllMocks());

describe('createStreamSource cache writes', () => {
	it.each([
		[
			'throws',
			() => {
				throw new ReferenceError('Worker is not defined');
			},
		],
		['rejects', () => Promise.reject(new Error('IndexedDB refused'))],
	])('a fetch succeeds when the cache write %s', async (_how, set) => {
		const error = vi.spyOn(console, 'error');
		const write = vi.spyOn(kvStore, 'set').mockImplementation(set);
		const store = make();
		await store.refresh();
		expect(write).toHaveBeenCalledTimes(2);
		expect(store.get()).toMatchObject({
			items: [{ id: 'a' }],
			meta: { total: 1 },
			loading: false,
			error: null,
		});
		expect(error).not.toHaveBeenCalled();
	});
});
