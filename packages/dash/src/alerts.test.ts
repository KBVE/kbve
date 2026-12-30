import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	alertsCardStatus,
	alertsStatus,
	createAlertsStore,
	formatRelative,
	type FiringAlert,
} from './alerts';
import type { DashGet } from './client';

const NOW = Date.parse('2026-12-22T22:17:00Z');

beforeEach(() => {
	vi.useFakeTimers({ now: NOW, toFake: ['Date'] });
});
afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
});

const row = (over: object) => ({
	timestamp: '2026-12-22 22:15:04.972',
	status: 'firing',
	alertname: 'KubeJobFailed',
	severity: 'warning',
	namespace: 'kbve',
	pod: 'ksm',
	service: 'ksm',
	summary: 'Job failed to complete.',
	starts_at: '2026-12-22 06:14:18.312',
	fingerprint: 'fa4faeaccce7d5d8',
	...over,
});
const watchdog = row({ alertname: 'Watchdog', severity: 'none', namespace: '', pod: '', service: '' });
const answers = (rows: object[]): DashGet => async () => Response.json({ rows, count: rows.length });
const quiet = () => vi.spyOn(console, 'warn').mockImplementation(() => {});

async function firing(rows: object[]) {
	const s = createAlertsStore(answers(rows));
	await s.firing.fetch('1h');
	return { status: s.firing.$status.get(), prints: s.firing.$data.get()?.map((a) => a.fingerprint) };
}

describe('the alerts store', () => {
	it('reports an unreadable session instead of loading forever', async () => {
		const unreadable = new Error('no worker');
		const warn = quiet();
		const s = createAlertsStore(async () => {
			throw unreadable;
		});
		await s.top.fetch('1h');
		expect(s.top.$status.get()).toBe('error');
		expect(warn).toHaveBeenCalledWith('[alerts] alerts/top failed:', unreadable);
	});

	it('drops an answer for a range no longer shown', async () => {
		let answer: (r: Response) => void = () => {};
		const s = createAlertsStore(() => new Promise<Response>((r) => (answer = r)));
		const slow = s.top.fetch('1h');
		s.$range.set('7d');
		answer(Response.json({ rows: [{ alertname: 'Old', distinct_instances: 1, total_events: 2, firing_events: 1 }], count: 1 }));
		await slow;
		expect(s.top.$data.get()).toBeNull();
	});

	it('takes the last figures down when a read fails, and says why', async () => {
		quiet();
		const rows = [{ severity: 'warning', distinct_alerts: 1, total_events: 1, firing_events: 1, resolved_events: 0 }];
		const get = vi.fn<DashGet>(answers(rows));
		const s = createAlertsStore(get);
		await s.severity.fetch('1h');
		expect(s.severity.$data.get()).toHaveLength(1);
		get.mockResolvedValue(new Response('', { status: 502 }));
		s.$range.set('7d');
		await s.severity.fetch('7d');
		expect(s.severity.$data.get()).toBeNull();
		expect(s.severity.$failure.get()).toEqual({ http: 502 });
	});

	it('keeps each client to its own alerts and its own range', async () => {
		const mine = createAlertsStore(answers([watchdog, row({})]));
		const other = createAlertsStore(answers([watchdog]));
		mine.$range.set('6h');
		await mine.firing.fetch('6h');
		expect(mine.firing.$data.get()).toHaveLength(1);
		expect(other.firing.$data.get()).toBeNull();
		expect(other.$range.get()).toBe('1h');
	});

	it('answers a poll from the cache and a refresh from the source', async () => {
		const get = vi.fn<DashGet>(answers([watchdog]));
		const s = createAlertsStore(get);
		await s.firing.fetch('1h');
		await s.firing.fetch('1h');
		expect(get).toHaveBeenCalledTimes(1);
		quiet();
		await s.refresh();
		expect(get).toHaveBeenCalledTimes(5);
	});

	it('reads no rows at all, not even Watchdog, as a dead feed rather than all clear', async () => {
		quiet();
		expect(await firing([])).toEqual({ status: 'error', prints: undefined });
	});

	it('reads a feed silent for over 15 minutes as dead, though the window still holds its rows', async () => {
		quiet();
		const sent = (at: string) => row({ alertname: 'Watchdog', severity: 'none', timestamp: at });
		expect((await firing([sent('2026-12-22 22:02:30.000')])).status).toBe('ok');
		expect((await firing([sent('2026-12-22 22:01:30.000')])).status).toBe('error');
	});

	it.each(['recent', 'severity', 'top'] as const)('reads an empty %s answer as a dead feed', async (name) => {
		quiet();
		const s = createAlertsStore(answers([]));
		await s[name].fetch('1h');
		expect(s[name].$status.get()).toBe('error');
		expect(s[name].$data.get()).toBeNull();
	});
});

describe('the alerts card', () => {
	const alert = (severity: string) => row({ severity }) as unknown as FiringAlert;

	it('is degraded only by an alert that asks for someone', () => {
		expect(alertsStatus([])).toBe('ok');
		expect(alertsStatus([alert('info'), alert('none')])).toBe('ok');
		expect(alertsStatus([alert('info'), alert('warning')])).toBe('degraded');
		expect(alertsStatus([alert('')])).toBe('degraded');
	});

	it('never reads a missing answer as all clear', () => {
		expect(alertsCardStatus(null, null, true)).toBe('loading');
		expect(alertsCardStatus(null, { http: null }, true)).toBe('unavailable');
		expect(alertsCardStatus(null, { http: 502 }, true)).toBe('error');
		expect(alertsCardStatus(null, { http: 502 }, false)).toBe('unavailable');
		expect(alertsCardStatus(null, { http: 403 }, true)).toBe('denied');
		expect(alertsCardStatus(null, { http: 401 }, true)).toBe('denied');
	});

	it('reads ClickHouse times as UTC', () => {
		vi.stubEnv('TZ', 'America/New_York');
		expect(formatRelative('2026-12-22 20:17:00.000')).toBe('2h ago');
		vi.unstubAllEnvs();
	});
});
