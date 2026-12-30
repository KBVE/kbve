import { act, renderHook } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
	heard: new Map<string, (e: { payload: boolean }) => unknown>(),
	order: [] as string[],
	watched: true,
}));
vi.mock('@tauri-apps/api/event', () => ({
	listen: async (event: string, heard: (e: { payload: boolean }) => unknown) => {
		h.heard.set(event, heard);
		return () => h.heard.delete(event);
	},
}));
vi.mock('@/bindings', () => ({
	commands: {
		alertsWatched: async () => h.watched,
		alertsRefreshDone: async () => void h.order.push('done'),
	},
}));
vi.mock('@/stores/auth', () => ({
	freshAccess: async (force: boolean) => {
		await new Promise((r) => setTimeout(r, 5));
		h.order.push(`refreshed force=${force}`);
	},
}));

import { refreshForAlerts, useAlertsWatched } from './alertRefresh';

beforeEach(() => {
	h.heard.clear();
	h.order.length = 0;
});

it.each([true, false])('says it is done only after the refresh is saved, force=%s', async (force) => {
	const stop = refreshForAlerts();
	await h.heard.get('alerts://refresh-session')!({ payload: force });
	expect(h.order).toEqual([`refreshed force=${force}`, 'done']);
	stop();
	await Promise.resolve();
	expect(h.heard.size).toBe(0);
});

it('follows whether alerts are watched', async () => {
	const { result, unmount } = renderHook(() => useAlertsWatched());
	expect(result.current).toBeNull();
	await act(async () => {});
	expect(result.current).toBe(true);
	act(() => void h.heard.get('alerts://watched')!({ payload: false }));
	expect(result.current).toBe(false);
	unmount();
});
