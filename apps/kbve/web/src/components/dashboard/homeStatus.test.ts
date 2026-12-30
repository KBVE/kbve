import { describe, expect, it } from 'vitest';
import {
	alertsStripView,
	edgeStatus,
	failureStatus,
	forgejoRepoTotal,
	kanbanBreakdown,
	gameOpsStatus,
	shouldAutoRefresh,
	updatedLabel,
} from './homeStatus';

const NOW = Date.parse('2026-11-05T12:00:00Z');
const ago = (ms: number) => new Date(NOW - ms).toISOString();

describe('failureStatus', () => {
	it('calls only a server reporting failure an outage', () => {
		expect(failureStatus(502, true)).toBe('error');
		expect(failureStatus(504, true)).toBe('error');
	});

	it('never claims an outage from a timeout, auth failure or missing upstream', () => {
		expect(failureStatus(null, true)).toBe('unavailable');
		expect(failureStatus(401, true)).toBe('unavailable');
		expect(failureStatus(403, true)).toBe('unavailable');
		expect(failureStatus(503, true)).toBe('unavailable');
	});

	it('blames nothing while the browser is offline', () => {
		expect(failureStatus(null, false)).toBe('unavailable');
	});
});

describe('health read from the data', () => {
	it('reads unanswered edge probes as degraded, never as down', () => {
		expect(edgeStatus(5, 5)).toBe('ok');
		expect(edgeStatus(4, 5)).toBe('degraded');
		expect(edgeStatus(0, 5)).toBe('degraded');
	});

	it('is degraded while any game is not fully up, and unknown with none listed', () => {
		expect(gameOpsStatus({ up: 5, games: 5 })).toBe('ok');
		expect(gameOpsStatus({ up: 4, games: 5 })).toBe('degraded');
		expect(gameOpsStatus({ up: 0, games: 0 })).toBe('unavailable');
	});
});

describe('kanbanBreakdown', () => {
	// Shape of public/data/dashboard/kanban.json: 354 in columns, 357 in the project.
	const cols = {
		Theory: 68,
		AI: 0,
		Todo: 23,
		Backlog: 9,
		Error: 21,
		Support: 0,
		Staging: 1,
		Review: 4,
		Done: 228,
	};

	it('keeps ideas, parked work and failures out of active', () => {
		const b = kanbanBreakdown(cols, 357);
		expect(b.active).toBe(28);
		expect(b.theory).toBe(68);
		expect(b.backlog).toBe(9);
		expect(b.error).toBe(21);
	});

	it('accounts for items that carry no status', () => {
		const b = kanbanBreakdown(cols, 357);
		expect(b.unsorted).toBe(3);
		expect(
			Object.values(b).reduce<number>((sum, n) => sum + (n ?? 0), 0),
		).toBe(357);
	});

	it('never reports a negative gap', () => {
		expect(kanbanBreakdown({ ...cols, Done: 500 }, 357).unsorted).toBe(0);
	});
});

describe('forgejoRepoTotal', () => {
	it('trusts X-Total-Count past the page size', () => {
		expect(forgejoRepoTotal('137', 50)).toEqual({ total: 137, exact: true });
	});

	it('calls a full page without the header a lower bound', () => {
		expect(forgejoRepoTotal(null, 50)).toEqual({ total: 50, exact: false });
	});

	it('treats a short page as the whole set', () => {
		expect(forgejoRepoTotal(null, 12)).toEqual({ total: 12, exact: true });
	});

	it('ignores a header smaller than what was returned', () => {
		expect(forgejoRepoTotal('3', 50)).toEqual({ total: 50, exact: false });
		expect(forgejoRepoTotal('abc', 50)).toEqual({ total: 50, exact: false });
	});
});

describe('alertsStripView', () => {
	it('drops the count and says why on error', () => {
		expect(alertsStripView(7, 'error')).toEqual({
			total: '—',
			count: null,
			message: 'Alerts unavailable',
		});
	});

	it('shows the count otherwise', () => {
		expect(alertsStripView(7, 'ok')).toEqual({ total: '7', count: 7, message: null });
		expect(alertsStripView(0, 'ok').total).toBe('0');
		expect(alertsStripView(null, 'loading')).toMatchObject({ total: '0', count: 0 });
	});
});

describe('shouldAutoRefresh', () => {
	const base = { lastUpdated: NOW - 6 * 60_000, now: NOW, visible: true, loading: false };
	it('refreshes a visible idle tab once the interval has passed', () => {
		expect(shouldAutoRefresh(base)).toBe(true);
	});
	it('waits while fresh, hidden, loading, or never loaded', () => {
		expect(shouldAutoRefresh({ ...base, lastUpdated: NOW - 60_000 })).toBe(false);
		expect(shouldAutoRefresh({ ...base, visible: false })).toBe(false);
		expect(shouldAutoRefresh({ ...base, loading: true })).toBe(false);
		expect(shouldAutoRefresh({ ...base, lastUpdated: null })).toBe(false);
	});
});

describe('updatedLabel', () => {
	const now = new Date(2026, 10, 5, 14, 5);
	it('is a bare time for today and carries the date otherwise', () => {
		expect(updatedLabel(new Date(2026, 10, 5, 9, 7), null, now)).toBe('09:07');
		expect(updatedLabel(new Date(2026, 10, 4, 23, 59), null, now)).toBe('Nov 4 23:59');
	});
	it('names the oldest cached figure', () => {
		const cached = new Date(2026, 10, 5, 14, 2).getTime();
		expect(updatedLabel(now, cached, now)).toBe('14:05 · cached 14:02');
	});
});
