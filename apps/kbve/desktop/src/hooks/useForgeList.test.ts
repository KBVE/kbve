import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

const h = vi.hoisted(() => ({ saved: [] as number[][] }));
vi.mock('@/bindings', () => ({
	commands: { checkGhAuth: async () => ({ authenticated: true }) },
}));
vi.mock('@/lib/forgeCache', () => ({
	loadCached: async () => null,
	saveCached: async (_k: string, _r: string, items: { number: number }[]) => {
		h.saved.push(items.map((i) => i.number));
		return new Date().toISOString();
	},
}));

import { useForgeList } from './useForgeList';

const mr = (number: number) => ({ number, updated_at: 't' });

describe('useForgeList', () => {
	beforeEach(() => {
		h.saved = [];
		vi.useFakeTimers();
	});
	afterEach(() => vi.useRealTimers());

	it('drops a merged MR while the board stays open', async () => {
		let open = [mr(1), mr(2)];
		const fetch = async () => ({ status: 'ok' as const, data: open });
		const { result, unmount } = renderHook(() =>
			useForgeList('mrs', 'a/b', fetch),
		);
		await act(() => vi.advanceTimersByTimeAsync(0));
		expect(result.current.items.map((i) => i.number)).toEqual([1, 2]);

		open = [mr(2)];
		await act(() => vi.advanceTimersByTimeAsync(3 * 60_000));
		expect(result.current.items.map((i) => i.number)).toEqual([2]);
		expect(h.saved.at(-1)).toEqual([2]);

		const reads = h.saved.length;
		unmount();
		await vi.advanceTimersByTimeAsync(10 * 60_000);
		expect(h.saved.length).toBe(reads);
	});
});
