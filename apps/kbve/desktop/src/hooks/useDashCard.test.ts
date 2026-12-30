import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

const h = vi.hoisted(() => ({ status: 200, waiting: false }));
vi.mock('@/lib/kbveFetch', () => ({
	dashGet: async () => {
		if (h.waiting) throw new WaitingError();
		return new Response('{}', { status: h.status });
	},
}));

import { WaitingError } from '@/lib/waiting';
import { useAuthStore } from '@/stores/auth';
import { useDashCard } from './useDashCard';

const fetchCard = async (get: (p: string) => Promise<Response>) => {
	const r = await get('/dashboard/x');
	return r.ok ? { n: 1 } : null;
};

describe('useDashCard', () => {
	it('reads a refused token as staff only, not an outage', async () => {
		h.status = 403;
		const { result } = renderHook(() =>
			useDashCard(fetchCard, () => 'ok', true),
		);
		await waitFor(() => expect(result.current.state.status).toBe('denied'));
	});

	it('calls a failing server down', async () => {
		h.status = 500;
		const { result } = renderHook(() =>
			useDashCard(fetchCard, () => 'ok', true),
		);
		await waitFor(() => expect(result.current.state.status).toBe('error'));
	});

	it('shows the data with the status it reports', async () => {
		h.status = 200;
		const { result } = renderHook(() =>
			useDashCard(fetchCard, () => 'degraded', true),
		);
		await waitFor(() => expect(result.current.state.status).toBe('degraded'));
		expect(result.current.state.data).toEqual({ n: 1 });
	});

	it('says it waits, and reads by itself once the connection is back', async () => {
		h.status = 200;
		h.waiting = true;
		useAuthStore.setState({ waiting: true, session: {} as never });
		const caught = async (get: (p: string) => Promise<Response>) =>
			fetchCard(get).catch(() => null);
		const { result } = renderHook(() => useDashCard(caught, () => 'ok', true));
		await waitFor(() => expect(result.current.state.status).toBe('waiting'));
		h.waiting = false;
		act(() => useAuthStore.setState({ waiting: false }));
		await waitFor(() => expect(result.current.state.status).toBe('ok'));
		useAuthStore.setState({ session: null });
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.restoreAllMocks();
	});

	it('stops polling while the window is hidden and catches up when shown', async () => {
		vi.useFakeTimers();
		const seen = vi.spyOn(document, 'visibilityState', 'get');
		const client = vi.fn(async () => new Response('{}'));
		const show = (state: DocumentVisibilityState) => {
			seen.mockReturnValue(state);
			document.dispatchEvent(new Event('visibilitychange'));
		};
		show('visible');
		renderHook(() => useDashCard(fetchCard, () => 'ok', true, client));
		await act(() => vi.advanceTimersByTimeAsync(120_000));
		expect(client).toHaveBeenCalledTimes(2);
		show('hidden');
		await act(() => vi.advanceTimersByTimeAsync(600_000));
		expect(client).toHaveBeenCalledTimes(2);
		await act(async () => show('visible'));
		expect(client).toHaveBeenCalledTimes(3);
		await act(async () => show('visible'));
		expect(client).toHaveBeenCalledTimes(3);
	});
});
