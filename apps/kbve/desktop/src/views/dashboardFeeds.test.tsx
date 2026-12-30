import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';

type Answer = (path: string) => Response | Promise<Response>;
const h = vi.hoisted(() => ({
	feed: (() => new Response('', { status: 503 })) as Answer,
	asked: [] as string[],
}));
vi.mock('../bindings', () => ({
	commands: { getTriageIssues: async () => ({ status: 'ok', data: [] }) },
}));
vi.mock('@/lib/alertRefresh', () => ({ useAlertsWatched: () => true }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@/stores/auth', () => ({
	useAuthStore: Object.assign(
		(pick: (s: object) => unknown) => pick({ session: {}, waiting: false }),
		{ subscribe: () => () => {} },
	),
}));
vi.mock('@/lib/kbveFetch', () => ({
	dashGet: () => new Promise(() => {}),
	metricsGet: () => new Promise(() => {}),
	feedGet: async (path: string) => {
		h.asked.push(path);
		return h.feed(path);
	},
}));

import { WaitingError } from '@/lib/waiting';
import { DashboardView } from './dashboard';

const TITLES = ['Security Audit', 'Release Radar'];
const card = (title: string) =>
	screen.getByRole('heading', { name: title }).closest('section')!;
const figures = (title: string) =>
	[...card(title).querySelectorAll('.dash-figure__value')].map((f) => f.textContent);
const FEEDS: Record<string, object> = {
	'/data/dashboard/security.json': {
		summary: { critical: 0, high: 1, medium: 21, low: 2, info: 29 },
		ecosystems: {},
	},
	'/data/dashboard/releases.json': {
		summary: { 'tag-pending': 2, 'changes-unreleased': 25, current: 11 },
		rows: [],
		total: 110,
		waiting: 27,
	},
};
const DAY = 24 * 60 * 60 * 1000;
const aged = (days: number) => (path: string) =>
	Response.json({
		...FEEDS[path],
		generated_at: new Date(Date.now() - days * DAY).toISOString(),
	});

beforeEach(() => {
	h.asked.length = 0;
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

describe('the Security Audit and Release Radar cards', () => {
	it.each<[string, Answer, string, string]>([
		['loading', () => new Promise(() => {}), 'Checking...', 'Asking kbve.com…'],
		['a refusal', () => Response.json({ summary: { critical: 0 }, total: 0 }, { status: 403 }), 'Staff only', 'Your account cannot read this card.'],
		['no upstream', () => new Response('', { status: 503 }), 'Unavailable', 'kbve.com did not return this card.'],
		['a web page instead', () => new Response('<!doctype html>'), 'Unavailable', 'kbve.com did not return this card.'],
		['no answer', () => Promise.reject(new Error('offline')), 'Unavailable', 'kbve.com did not return this card.'],
		['no connection', () => Promise.reject(new WaitingError()), 'Waiting', 'Waiting for a connection to KBVE.'],
	])('%s', async (_name, answer, status, note) => {
		h.feed = answer;
		render(<DashboardView />);
		for (const title of TITLES) {
			await waitFor(() => {
				expect(within(card(title)).getByText(status)).toBeTruthy();
				expect(within(card(title)).getByText(note)).toBeTruthy();
			});
			expect(figures(title)).toEqual([]);
		}
	});

	it('show their figures and age, asking for nothing else', async () => {
		h.feed = aged(3);
		render(<DashboardView />);
		for (const title of TITLES) {
			await within(card(title)).findByText('Operational');
			expect(within(card(title)).getByText('Updated 3d ago')).toBeTruthy();
		}
		expect(figures('Security Audit')).toEqual(['0', '1', '21', '53']);
		expect(figures('Release Radar')).toEqual(['110', '27', '2', '25']);
		expect([...h.asked].sort()).toEqual([
			'/data/dashboard/releases.json',
			'/data/dashboard/security.json',
		]);
	});

	it('have a dash for a count left out', async () => {
		h.feed = () =>
			Response.json({ generated_at: new Date().toISOString(), summary: { high: 0 } });
		render(<DashboardView />);
		await waitFor(() => expect(figures('Security Audit')).toEqual(['—', '0', '—', '—']));
		expect(within(card('Security Audit')).getByText('Unavailable')).toBeTruthy();
		expect(figures('Release Radar')).toEqual(['—', '—', '—', '—']);
		expect(within(card('Release Radar')).getByText('Unavailable')).toBeTruthy();
	});

	it('Security is not Operational without its high count', async () => {
		h.feed = () =>
			Response.json({ generated_at: new Date().toISOString(), summary: { critical: 0 } });
		render(<DashboardView />);
		await waitFor(() => expect(figures('Security Audit')).toEqual(['0', '—', '—', '—']));
		expect(within(card('Security Audit')).getByText('Unavailable')).toBeTruthy();
	});

	it('read as stale and of unknown age when dated in the future', async () => {
		h.feed = aged(-30);
		render(<DashboardView />);
		for (const title of TITLES) {
			await within(card(title)).findByText('Stale');
			expect(within(card(title)).getByText('Age unknown')).toBeTruthy();
		}
	});

	it('read as stale once a weekly run was missed', async () => {
		h.feed = aged(10);
		render(<DashboardView />);
		for (const title of TITLES) {
			await within(card(title)).findByText('Stale');
			expect(within(card(title)).getByText('Updated 10d ago, overdue')).toBeTruthy();
		}
	});
});
