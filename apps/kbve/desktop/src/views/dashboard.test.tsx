import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';

const h = vi.hoisted(() => ({
	triage: { status: 'ok', data: [] } as object,
}));
vi.mock('../bindings', () => ({
	commands: { getTriageIssues: async () => h.triage },
}));
vi.mock('@/lib/alertRefresh', () => ({ useAlertsWatched: () => true }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@/lib/kbveFetch', () => ({
	dashGet: () => new Promise(() => {}),
	metricsGet: () => new Promise(() => {}),
	feedGet: () => new Promise(() => {}),
}));
vi.mock('@/stores/auth', () => ({
	useAuthStore: Object.assign(
		(pick: (s: object) => unknown) => pick({ session: {} }),
		{ subscribe: () => () => {} },
	),
}));
vi.mock('@kbve/dash', async (real) => ({
	...(await real<object>()),
	triageKey: () => 'talos/1',
}));
vi.mock('@/hooks/useDashCard', () => ({
	useDashCard: (_fetch: unknown, statusOf: { name: string }) => ({
		reload: async () => undefined,
		state:
			statusOf.name === 'errorsStatus'
				? {
						status: 'degraded',
						data: {
							minutes: 60,
							groups: [
								{
									pod_namespace: 'talos',
									service: 'x',
									signature: 'boom',
									sample: 'boom',
									cnt: 1,
									first_seen: '2026-12-22 00:00:00',
									last_seen: '2026-12-22 00:00:00',
								},
							],
						},
					}
				: { status: 'loading', data: null },
	}),
}));

import { DashboardView } from './dashboard';

const filed = {
	status: 'ok',
	data: [{ key: 'talos/1', number: 77, state: 'opened', url: 'u' }],
};
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));

describe('the Errors card', () => {
	beforeEach(() => vi.useFakeTimers());
	afterEach(() => vi.useRealTimers());

	it('does not call an error unfiled when GitLab could not be read', async () => {
		h.triage = { status: 'error', error: '429' };
		render(<DashboardView />);
		await settle();
		expect(screen.queryByText('not filed')).toBeNull();
		expect(screen.getByText('issues not read')).toBeTruthy();
	});

	it('links an issue filed after the dashboard was opened', async () => {
		h.triage = { status: 'ok', data: [] };
		render(<DashboardView />);
		await settle();
		expect(screen.getByText('not filed')).toBeTruthy();
		h.triage = filed;
		await settle(6 * 60_000);
		expect(screen.getByText('#77')).toBeTruthy();
		h.triage = { status: 'error', error: '429' };
		await settle(6 * 60_000);
		expect(screen.getByText('#77')).toBeTruthy();
	});
});
