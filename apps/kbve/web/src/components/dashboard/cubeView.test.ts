import { describe, expect, it } from 'vitest';
import {
	bucketLabel,
	fmtInt,
	fmtPct,
	granularityOf,
	legendHtml,
	logStack,
	queries,
	rangeToDateRange,
	ranked,
	rankedHtml,
	signupStack,
	signupSummary,
	sparkSvg,
	stats,
	type CubeRow,
} from './cubeView';

// Local wall-clock stamps with no offset, as Cube returns them.
const local = (y: number, m: number, d = 1, h = 0) => {
	const p = (n: number) => String(n).padStart(2, '0');
	return `${y}-${p(m)}-${p(d)}T${p(h)}:00:00.000`;
};
const NOW = new Date(2026, 10, 22, 12).getTime();

describe('ranked', () => {
	it('sums by dimension, sorts desc, coerces, drops null and empty', () => {
		const rows: CubeRow[] = [
			{ 'ch_logs.service': 'api', 'ch_logs.count': '3' },
			{ 'ch_logs.service': 'api', 'ch_logs.count': 2 },
			{ 'ch_logs.service': 'worker', 'ch_logs.count': 10 },
			{ 'ch_logs.service': null, 'ch_logs.count': 99 },
			{ 'ch_logs.service': '', 'ch_logs.count': 99 },
			{ 'ch_logs.service': 'gw', 'ch_logs.count': 'nan' },
		];
		expect(ranked(rows, 'ch_logs.service', 'ch_logs.count').map((r) => [r.label, r.value])).toEqual([
			['worker', 10],
			['api', 5],
			['gw', 0],
		]);
	});

	it('maps federated player rows', () => {
		const rows: CubeRow[] = [
			{ 'pg_mc_player.player_name': 'steve', 'ch_mc_snapshots.count': 5 },
			{ 'pg_mc_player.player_name': 'alex', 'ch_mc_snapshots.count': 12 },
		];
		expect(ranked(rows, 'pg_mc_player.player_name', 'ch_mc_snapshots.count')[0]).toEqual({ label: 'alex', value: 12 });
	});

	it('draws bars against the largest and escapes labels', () => {
		const html = rankedHtml([
			{ label: '<b>', value: 10 },
			{ label: 'b', value: 5 },
		]);
		expect(html).toContain('&lt;b&gt;');
		expect(html).toContain('--cb-w:100.0%');
		expect(html).toContain('--cb-w:50.0%');
	});
});

describe('logStack', () => {
	it('buckets by the granularity key, folds warning into warn, orders errors first', () => {
		const rows: CubeRow[] = [
			{ 'ch_logs.timestamp.day': local(2026, 11, 2), 'ch_logs.level': 'INFO', 'ch_logs.count': 70 },
			{ 'ch_logs.timestamp.day': local(2026, 11, 1), 'ch_logs.level': 'error', 'ch_logs.count': 5 },
			{ 'ch_logs.timestamp.day': local(2026, 11, 1), 'ch_logs.level': 'warning', 'ch_logs.count': 3 },
			{ 'ch_logs.timestamp.day': local(2026, 11, 1), 'ch_logs.level': 'trace', 'ch_logs.count': 2 },
			{ 'ch_logs.timestamp.day': null, 'ch_logs.level': 'info', 'ch_logs.count': 999 },
		];
		const s = logStack(rows, 'day');
		expect(s.keys).toEqual(['error', 'warn', 'info', 'other']);
		expect(s.buckets.map((b) => b.total)).toEqual([10, 70]);
		expect(s.total).toBe(80);
		expect(s.totals).toEqual({ error: 5, warn: 3, info: 70, other: 2 });
	});

	it('legend lists each level with its total', () => {
		const s = logStack([{ 'ch_logs.timestamp.hour': local(2026, 11, 1, 3), 'ch_logs.level': 'error', 'ch_logs.count': 12000 }], 'hour');
		expect(legendHtml(s)).toContain('data-level="error"');
		expect(legendHtml(s)).toContain('12.0k');
	});
});

describe('signups', () => {
	const rows: CubeRow[] = [
		{ 'pg_users.created_at.month': local(2026, 9), 'pg_users.count': 4 },
		{ 'pg_users.created_at.month': local(2026, 10), 'pg_users.count': 10 },
		{ 'pg_users.created_at.month': local(2026, 11), 'pg_users.count': 18 },
	];

	it('compares this calendar month with the last', () => {
		const sum = signupSummary(signupStack(rows), NOW);
		expect(sum).toMatchObject({ users: 32, thisMonth: 18, lastMonth: 10, delta: 8, thisLabel: 'Nov', lastLabel: 'Oct' });
	});

	it('a month with no bucket counts as zero rather than shifting the comparison', () => {
		const sum = signupSummary(signupStack(rows.slice(0, 2)), new Date(2026, 11, 3).getTime());
		expect(sum.thisMonth).toBe(0);
		expect(sum.lastMonth).toBe(0);
		expect(sum.thisLabel).toBe('Dec');
	});

	it('has no keys when nobody signed up', () => {
		expect(signupStack([]).keys).toEqual([]);
	});
});

describe('stats', () => {
	const logs = logStack(
		[
			{ 'ch_logs.timestamp.day': local(2026, 11, 1), 'ch_logs.level': 'info', 'ch_logs.count': 75 },
			{ 'ch_logs.timestamp.day': local(2026, 11, 1), 'ch_logs.level': 'error', 'ch_logs.count': 25 },
		],
		'day',
	);
	const signups = signupStack([
		{ 'pg_users.created_at.month': local(2026, 10), 'pg_users.count': 20 },
		{ 'pg_users.created_at.month': local(2026, 11), 'pg_users.count': 5 },
	]);

	it('reads error rate, users and a signed month delta', () => {
		const s = stats({ logs, logsError: false, signups, signupsError: false, range: '7d', now: NOW });
		expect(s.errors).toMatchObject({ value: '25', tone: 'crit' });
		expect(s.errors.note).toBe('Of 100 log lines in the last 7 days');
		expect(s.rate.value).toBe('25.0%');
		expect(s.users.value).toBe('25');
		expect(s.delta.value).toBe('-15');
		expect(s.delta.note).toBe('Nov so far (5) against Oct (20)');
	});

	it('says there is nothing to measure rather than 0%', () => {
		const s = stats({ logs: logStack([], 'day'), logsError: false, signups: signupStack([]), signupsError: false, range: '24h', now: NOW });
		expect(s.rate.value).toBe('—');
		expect(s.errors.note).toBe('No log lines in the last 24 hours');
		expect(s.delta.value).toBe('0');
	});

	it('loading shows an ellipsis and a failure a dash', () => {
		const s = stats({ logs: null, logsError: false, signups: null, signupsError: true, range: '7d', now: NOW });
		expect(s.errors.value).toBe('…');
		expect(s.users).toEqual({ value: '—', note: 'Could not load' });
	});
});

describe('queries and ranges', () => {
	it('maps ranges to Cube date ranges and granularities', () => {
		expect(rangeToDateRange('24h')).toBe('last 24 hours');
		expect(rangeToDateRange('30d')).toBe('last 30 days');
		expect(rangeToDateRange('all')).toBeUndefined();
		expect(granularityOf('24h')).toBe('hour');
		expect(granularityOf('7d')).toBe('day');
		expect(granularityOf('all')).toBe('week');
	});

	it('scopes log queries to the range and keeps signups and players unbounded', () => {
		const q = queries('7d', 'Europe/Berlin');
		expect(q.logs.timeDimensions).toEqual([{ dimension: 'ch_logs.timestamp', dateRange: 'last 7 days', granularity: 'day' }]);
		expect(q.services.limit).toBe(8);
		expect(q.namespaces.dimensions).toEqual(['ch_logs.pod_namespace']);
		expect(q.signups.timeDimensions).toEqual([{ dimension: 'pg_users.created_at', granularity: 'month' }]);
		expect(q.players.timeDimensions).toBeUndefined();
		expect(q.logs.timezone).toBe('Europe/Berlin');
		expect(queries('all', 'UTC').logs.timeDimensions![0]).not.toHaveProperty('dateRange');
	});
});

describe('formatting', () => {
	it('fmtInt keeps small numbers exact and compacts large ones, sign included', () => {
		expect(fmtInt(1234)).toBe('1,234');
		expect(fmtInt(12_345)).toBe('12.3k');
		expect(fmtInt(2_500_000)).toBe('2.5M');
		expect(fmtInt(-15)).toBe('-15');
		expect(fmtInt(-12_345)).toBe('-12.3k');
	});

	it('fmtPct guards non-finite and keeps precision for small rates', () => {
		expect(fmtPct(12.34)).toBe('12.3%');
		expect(fmtPct(0.456)).toBe('0.46%');
		expect(fmtPct(Number.NaN)).toBe('—');
	});

	it('labels buckets per granularity', () => {
		const t = new Date(2026, 10, 21, 7).getTime();
		expect(bucketLabel(t, 'hour')).toBe('07:00');
		expect(bucketLabel(t, 'hour', true)).toBe('Nov 21, 07:00');
		expect(bucketLabel(t, 'day')).toBe('Nov 21');
		expect(bucketLabel(t, 'week')).toBe('Week of Nov 21');
		expect(bucketLabel(t, 'month')).toBe('Nov 2026');
	});

	it('sparkline needs two points', () => {
		expect(sparkSvg([3])).toBe('');
		expect(sparkSvg([0, 4, 2])).toContain('class="cb-spark__line"');
	});
});
