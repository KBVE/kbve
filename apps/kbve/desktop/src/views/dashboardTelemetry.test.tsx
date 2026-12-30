import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

type Answer = (path: string) => Response | Promise<Response>;
const h = vi.hoisted(() => ({
	dash: (() => new Response('', { status: 502 })) as Answer,
	metrics: (() => new Response('', { status: 502 })) as Answer,
	waiting: false,
	backs: [] as (() => void)[],
}));
vi.mock('../bindings', () => ({
	commands: { getTriageIssues: async () => ({ status: 'ok', data: [] }) },
}));
vi.mock('@/lib/alertRefresh', () => ({ useAlertsWatched: () => true }));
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
	dashGet: async (path: string) => h.dash(path),
	metricsGet: async (path: string) => h.metrics(path),
	feedGet: () => new Promise(() => {}),
}));

import { WaitingError } from '@/lib/waiting';
import { DashboardView } from './dashboard';

const card = (title: string) =>
	screen.getByRole('heading', { name: title }).closest('section')!;
const figures = () =>
	[...card('Frontend health').querySelectorAll('.dash-figure__value')].map(
		(f) => f.textContent,
	);
const vital = {
	project: 'astro-kbve', metric: 'lcp', renderer: null, samples: '4', sessions: '1',
	p50: '1', p75: '1200', p95: '3', first_seen: '', last_seen: '',
};
const metrics =
	(groups: object[], perf: object[]): Answer =>
	(path) =>
		Response.json(path.startsWith('/api/v1/groups') ? { groups } : { perf });
const rows =
	(by: Record<string, object[]>): Answer =>
	(path) => {
		const r = by[path.split('/v1/')[1]] ?? [];
		return Response.json({ rows: r, count: r.length });
	};
const request = { bucket: '2026-12-22 14:30:00', reqs: 3 };

beforeEach(() => {
	h.waiting = false;
	h.backs.length = 0;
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

describe('the Frontend health and ROWS Telemetry cards', () => {
	it.each<[string, Answer, string, string]>([
		['loading', () => new Promise(() => {}), 'Checking...', 'Asking kbve.com…'],
		['staff only', () => new Response('', { status: 403 }), 'Staff only', 'Your account cannot read this card.'],
		['no upstream', () => new Response('', { status: 503 }), 'Unavailable', 'kbve.com did not return this card.'],
		['no answer', () => Promise.reject(new Error('offline')), 'Unavailable', 'kbve.com did not return this card.'],
		['a redirect', () => new Response('', { status: 302 }), 'Unavailable', 'kbve.com did not return this card.'],
	])('%s', async (_name, answer, status, note) => {
		h.dash = h.metrics = answer;
		render(<DashboardView />);
		for (const title of ['Frontend health', 'ROWS Telemetry'])
			await waitFor(() => {
				expect(within(card(title)).getByText(status)).toBeTruthy();
				expect(within(card(title)).getByText(note)).toBeTruthy();
			});
		expect(figures()).toEqual([]);
	});

	it('say they wait for the sign-in, and read again once the connection is back', async () => {
		h.waiting = true;
		h.dash = h.metrics = () => Promise.reject(new WaitingError());
		const { rerender } = render(<DashboardView />);
		for (const title of ['Frontend health', 'ROWS Telemetry']) {
			expect(await within(card(title)).findByText('Waiting')).toBeTruthy();
			expect(within(card(title)).getByText('Waiting for a connection to KBVE.')).toBeTruthy();
		}
		h.waiting = false;
		h.dash = rows({ 'rows/requests': [request] });
		h.metrics = metrics([], [vital]);
		h.backs.forEach((back) => back());
		rerender(<DashboardView />);
		for (const title of ['Frontend health', 'ROWS Telemetry'])
			expect(await within(card(title)).findByText('Operational')).toBeTruthy();
	});
});

describe('the Frontend health card', () => {
	it('draws the metrics service\'s answer, a true zero and a dash for no samples', async () => {
		h.metrics = metrics([], [vital]);
		render(<DashboardView />);
		await within(card('Frontend health')).findByText('Operational');
		expect(figures()).toEqual(['0', '0', '1.20 s', '—']);
	});

	it('is Unavailable, not zero, when a day brought nothing at all', async () => {
		h.metrics = metrics([], []);
		render(<DashboardView />);
		await within(card('Frontend health')).findByText('Unavailable');
		expect(figures()).toEqual([]);
	});
});

describe('the ROWS Telemetry card', () => {
	it('draws the traced requests', async () => {
		h.dash = rows({
			'rows/requests': [request],
			'rows/endpoints': [{ path: '/api/Users/Login', n: 7, p50: 1, p95: 2, p99: 3 }],
		});
		render(<DashboardView />);
		const rowsCard = within(card('ROWS Telemetry'));
		expect(await rowsCard.findByText('/api/Users/Login')).toBeTruthy();
		expect(rowsCard.getByText('Operational')).toBeTruthy();
	});

	it('is no all-clear for a window without a request', async () => {
		h.dash = rows({});
		render(<DashboardView />);
		const rowsCard = within(card('ROWS Telemetry'));
		expect(await rowsCard.findByText('Unavailable')).toBeTruthy();
		expect(rowsCard.getAllByText('No requests traced in this window')).toHaveLength(4);
	});

	it('keeps the figures it has while it waits', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'Date'] });
		try {
			h.dash = rows({ 'rows/requests': [request] });
			const { rerender } = render(<DashboardView />);
			const rowsCard = within(card('ROWS Telemetry'));
			await rowsCard.findByText('Operational');
			h.waiting = true;
			h.dash = () => Promise.reject(new WaitingError());
			vi.advanceTimersByTime(30_000);
			rerender(<DashboardView />);
			expect(await rowsCard.findByText('Waiting')).toBeTruthy();
			expect(await rowsCard.findByText('Could not refresh')).toBeTruthy();
		} finally {
			vi.useRealTimers();
		}
	});

	it('keeps its range buttons when a new range cannot be read', async () => {
		h.dash = rows({ 'rows/requests': [request] });
		render(<DashboardView />);
		const rowsCard = within(card('ROWS Telemetry'));
		await rowsCard.findByText('Operational');
		h.dash = () => new Response('', { status: 503 });
		fireEvent.click(rowsCard.getByText('6h'));
		expect(await rowsCard.findByText('Unavailable')).toBeTruthy();
		expect(rowsCard.getAllByText('Could not load')).toHaveLength(4);
		expect(rowsCard.getByText('6h').getAttribute('aria-pressed')).toBe('true');
	});
});
