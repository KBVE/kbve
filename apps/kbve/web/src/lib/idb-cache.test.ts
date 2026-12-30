// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cacheThenLoad } from './idb-cache';

const SHELF = { freshMs: 1000, keepMs: 10_000 };
const run = async (load: () => Promise<number | null>) => {
	const seen: number[] = [];
	await cacheThenLoad('k', SHELF, load, (v) => seen.push(v));
	return seen;
};

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'] });
	localStorage.clear();
});
afterEach(() => vi.useRealTimers());

describe('cacheThenLoad', () => {
	it('asks once, then answers from the shelf while it is fresh', async () => {
		const load = vi.fn(async () => 1);
		expect(await run(load)).toEqual([1]);
		vi.setSystemTime(Date.now() + 900);
		expect(await run(load)).toEqual([1]);
		expect(load).toHaveBeenCalledTimes(1);
	});

	it('uses a stale answer at once and the new one when it differs', async () => {
		await run(async () => 1);
		vi.setSystemTime(Date.now() + 5000);
		expect(await run(async () => 2)).toEqual([1, 2]);
		vi.setSystemTime(Date.now() + 5000);
		expect(await run(async () => 2)).toEqual([2]);
	});

	it('keeps what is held when the network fails, but not past its keep', async () => {
		await run(async () => 1);
		vi.setSystemTime(Date.now() + 5000);
		expect(await run(async () => Promise.reject(new Error('down')))).toEqual([1]);
		vi.setSystemTime(Date.now() + 20_000);
		expect(await run(async () => null)).toEqual([]);
	});

	it('survives a damaged record', async () => {
		localStorage.setItem('idbc:k', '{"key":"k","value":"{","ts":' + Date.now() + '}');
		expect(await run(async () => 3)).toEqual([3]);
	});
});
