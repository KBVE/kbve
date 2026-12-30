import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';

const h = vi.hoisted(() => ({
	watched: true as boolean | null,
	waiting: false,
	backs: [] as (() => void)[],
	answer: (_path: string): Response | Promise<Response> => new Response('', { status: 502 }),
}));
vi.mock('../bindings', () => ({
	commands: { getTriageIssues: async () => ({ status: 'ok', data: [] }) },
}));
vi.mock('@/lib/alertRefresh', () => ({ useAlertsWatched: () => h.watched }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@/stores/auth', () => ({
	useAuthStore: Object.assign(
		(pick: (s: object) => unknown) => pick({ session: {}, waiting: h.waiting }),
		{
			subscribe: (heard: (s: object, was: object) => void) => {
				h.backs.push(() => heard({ session: {}, waiting: false }, { waiting: true }));
				return () => {};
			},
		},
	),
}));
vi.mock('@/lib/kbveFetch', () => ({
	dashGet: async (path: string) => h.answer(path),
	metricsGet: async (path: string) => h.answer(path),
	feedGet: () => new Promise(() => {}),
}));

import { DashboardView } from './dashboard';

const card = (title: string) =>
	screen.getByRole('heading', { name: title }).closest('section')!;
const rows = (r: object[]) => Response.json({ rows: r, count: r.length });
const at = () => new Date().toISOString().replace('T', ' ').replace('Z', '');
const alert = (alertname: string, severity: string) => ({
	timestamp: at(),
	status: 'firing',
	alertname,
	severity,
	namespace: '',
	pod: '',
	service: '',
	summary: '',
	starts_at: at(),
	fingerprint: alertname,
});

beforeEach(() => {
	h.backs.length = 0;
	h.waiting = false;
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	vi.stubGlobal(
		'ResizeObserver',
		class {
			observe() {}
			unobserve() {}
			disconnect() {}
		},
	);
});

describe('the Alerts and Log Aggregation cards', () => {
	it.each([
		['loading', () => new Promise<Response>(() => {}), 'Checking...', 'Asking kbve.com…'],
		['staff only', () => new Response('', { status: 403 }), 'Staff only', 'Your account cannot read this card.'],
		['no answer', () => new Response('', { status: 503 }), 'Unavailable', 'kbve.com did not return this card.'],
		['no rows', () => rows([]), 'Unavailable', 'kbve.com did not return this card.'],
	])('%s', async (_name, answer, status, note) => {
		h.answer = answer;
		render(<DashboardView />);
		for (const title of ['Alerts', 'Log Aggregation'])
			await waitFor(() => {
				expect(within(card(title)).getByText(status)).toBeTruthy();
				expect(within(card(title)).getByText(note)).toBeTruthy();
			});
	});

	it('the Alerts card says it waits, and reads again once the connection is back', async () => {
		h.waiting = true;
		h.answer = () => Promise.reject(new Error('Waiting for a connection to KBVE'));
		const { rerender } = render(<DashboardView />);
		expect(await within(card('Alerts')).findByText('Waiting')).toBeTruthy();
		expect(within(card('Alerts')).getByText('Waiting for a connection to KBVE.')).toBeTruthy();
		h.waiting = false;
		h.answer = () => rows([alert('Watchdog', 'none'), alert('NodeDown', 'critical')]);
		h.backs.forEach((back) => back());
		rerender(<DashboardView />);
		expect(await within(card('Alerts')).findByText('NodeDown')).toBeTruthy();
	});

	it('draw what kbve.com answers', async () => {
		h.answer = (path) =>
			path.endsWith('/alerts/firing')
				? rows([alert('Watchdog', 'none'), alert('NodeDown', 'critical')])
				: path.endsWith('/stats')
					? rows([{ pod_namespace: 'a', service: 's', level: 'error', cnt: 7 }])
					: new Response('', { status: 502 });
		render(<DashboardView />);
		expect(await within(card('Alerts')).findByText('NodeDown')).toBeTruthy();
		expect(within(card('Alerts')).getByText('Degraded')).toBeTruthy();
		const logs = await within(card('Log Aggregation')).findByText('Errors');
		expect(logs.previousSibling!.textContent).toBe('7');
	});

	it.each([
		[true, 'Operational'],
		[null, 'Operational'],
		[false, 'Not watched'],
	])('nothing firing while watched is %s reads %s', async (watched, status) => {
		h.watched = watched;
		h.answer = () => rows([alert('Watchdog', 'none')]);
		render(<DashboardView />);
		expect(await within(card('Alerts')).findByText(status)).toBeTruthy();
	});

	it('an alert that fires still degrades the card while unwatched', async () => {
		h.watched = false;
		h.answer = () => rows([alert('Watchdog', 'none'), alert('NodeDown', 'critical')]);
		render(<DashboardView />);
		expect(await within(card('Alerts')).findByText('Degraded')).toBeTruthy();
	});
});
