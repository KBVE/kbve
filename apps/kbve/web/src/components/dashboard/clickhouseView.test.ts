import { describe, expect, it } from 'vitest';
import {
	ago,
	comparable,
	delta,
	direction,
	isNew,
	bucketFor,
	niceMax,
	searchFrom,
	volumeCeiling,
	shapeVolume,
	volumeSvg,
	compact,
	errorGroupsHtml,
	logRowsHtml,
	namespaceRowsHtml,
	parseTs,
	readFilters,
	shapeStats,
	toneOf,
	writeFilters,
} from './clickhouseView';

const stat = (pod_namespace: string, service: string, level: string, cnt: number) => ({
	pod_namespace,
	service,
	level,
	cnt,
});

describe('toneOf', () => {
	it('folds every emitter spelling into four tones', () => {
		expect(toneOf('ERROR')).toBe('error');
		expect(toneOf('fatal')).toBe('error');
		expect(toneOf('warning')).toBe('warn');
		expect(toneOf('warn')).toBe('warn');
		expect(toneOf('info')).toBe('info');
		expect(toneOf('debug')).toBe('other');
		expect(toneOf('')).toBe('other');
	});
});

describe('shapeStats', () => {
	const view = shapeStats([
		stat('buildkit', 'buildkitd', 'warning', 5708),
		stat('buildkit', 'buildkitd', 'info', 2),
		stat('talos', 'cri', 'error', 177),
		stat('talos', 'cri', 'warn', 548),
		stat('talos', 'kubelet', 'info', 72),
		stat('quiet', 'svc', 'info', 9),
		stat('empty', 'svc', 'error', 0),
	]);

	it('totals every level across namespaces', () => {
		expect(view.all).toEqual({ total: 6516, error: 177, warn: 6256, info: 83, other: 0 });
		expect(view.services).toBe(4);
	});

	it('puts namespaces with errors ahead of louder ones without', () => {
		expect(view.namespaces.map((n) => n.name)).toEqual(['talos', 'buildkit', 'quiet']);
	});

	it('keeps each namespace’s services, troubled first', () => {
		expect(view.namespaces[0].services.map((s) => s.name)).toEqual(['cri', 'kubelet']);
		expect(view.namespaces[0].services[0]).toMatchObject({ error: 177, warn: 548, total: 725 });
	});

	it('drops rows that counted nothing', () => {
		expect(view.namespaces.find((n) => n.name === 'empty')).toBeUndefined();
	});
});

describe('filters in the URL', () => {
	it('round-trips and leaves defaults out', () => {
		const f = readFilters('?range=24h&ns=talos&level=error&q=ContainerStatus');
		expect(f).toEqual({ range: '24h', ns: 'talos', svc: '', pod: '', level: 'error', q: 'ContainerStatus', from: 0, to: 0, hb: false });
		expect(writeFilters(f)).toBe('?range=24h&ns=talos&level=error&q=ContainerStatus');
		expect(writeFilters(readFilters(''))).toBe('');
	});

	it('refuses values the page does not offer', () => {
		expect(readFilters('?range=9y&level=trace')).toMatchObject({ range: '6h', level: '' });
	});
});

describe('time', () => {
	it('reads ClickHouse datetimes as UTC', () => {
		expect(parseTs('2026-11-20 16:37:39.123')).toBe(Date.parse('2026-11-20T16:37:39.123Z'));
		expect(Number.isNaN(parseTs(''))).toBe(true);
	});

	it('says how long ago', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		expect(ago(now - 30_000, now)).toBe('30s ago');
		expect(ago(now - 5 * 60_000, now)).toBe('5m ago');
		expect(ago(now - 3 * 3_600_000, now)).toBe('3h ago');
		expect(ago(now - 72 * 3_600_000, now)).toBe('3d ago');
	});
});

it('compacts large counts for tight columns', () => {
	expect(compact(999)).toBe('999');
	expect(compact(1200)).toBe('1.2k');
	expect(compact(34_567)).toBe('35k');
	expect(compact(1_100_000)).toBe('1.1M');
});

describe('markup', () => {
	it('escapes log text it did not write', () => {
		const html = logRowsHtml([
			{
				timestamp: '2026-11-20 16:37:39',
				pod_namespace: 'kbve',
				service: 'envoy',
				level: 'error',
				message: '<script>alert(1)</script>',
				pod_name: 'p',
				metadata: '{"a":1}',
			} as never,
		]);
		expect(html).not.toContain('<script>');
		expect(html).toContain('&lt;script&gt;');
		expect(html).toContain('data-tone="error"');
	});

	it('marks the picked namespace', () => {
		const { namespaces } = shapeStats([stat('a', 's', 'info', 1), stat('b', 's', 'info', 2)]);
		const html = namespaceRowsHtml(namespaces, 'a');
		expect(html).toMatch(/data-ns="a" data-selected/);
		expect(html).toContain('aria-pressed="true"');
	});

	it('scales the digest meter to the largest group', () => {
		const html = errorGroupsHtml(
			[
				{ pod_namespace: 'talos', service: 'cri', signature: 'x', cnt: 100, first_seen: '', last_seen: '2026-11-20 12:00:00', trend: [], sample: 's' },
				{ pod_namespace: 'kbve', service: 'envoy', signature: 'y', cnt: 25, first_seen: '', last_seen: '2026-11-20 12:00:00', trend: [], sample: 's' },
			],
			Date.parse('2026-11-20T12:05:00Z'),
		);
		expect(html).toContain('--chx-scale:1.0000');
		expect(html).toContain('--chx-scale:0.2500');
		expect(html).toContain('5m ago');
	});
});

describe('volume', () => {
	it('keeps about seventy bars per range, capped at the proxy’s hour', () => {
		expect(bucketFor(60)).toBe(60);
		expect(bucketFor(360)).toBe(300);
		expect(bucketFor(1440)).toBe(1800);
		expect(bucketFor(4320)).toBe(3600);
		expect(bucketFor(10080)).toBe(3600);
	});

	it('lays down every bucket so a quiet stretch reads as quiet', () => {
		const now = Date.parse('2026-11-20T12:00:30Z');
		const b = shapeVolume(
			[
				{ bucket: '2026-11-20 11:58:00', tone: 'error', cnt: 3 },
				{ bucket: '2026-11-20 11:58:00', tone: 'warn', cnt: 2 },
				{ bucket: '2026-11-20 12:00:00', tone: 'info', cnt: 9 },
				{ bucket: '2026-11-19 00:00:00', tone: 'info', cnt: 99 },
			],
			5,
			60,
			now,
		);
		expect(b.map((x) => new Date(x.at).toISOString().slice(11, 16))).toEqual([
			'11:56', '11:57', '11:58', '11:59', '12:00',
		]);
		expect(b[2]).toMatchObject({ error: 3, warn: 2, total: 5 });
		expect(b[1].total).toBe(0);
		expect(b[4].info).toBe(9);
	});

	it('rounds the axis ceiling up to a number worth labelling', () => {
		expect(niceMax(0)).toBe(4);
		expect(niceMax(87)).toBe(100);
		expect(niceMax(1234)).toBe(2000);
		expect(niceMax(2400)).toBe(2500);
	});

	it('stacks error at the base and leaves empty tones out', () => {
		const { svg, max } = volumeSvg([
			{ at: 0, total: 50, error: 10, warn: 40, info: 0, other: 0 },
			{ at: 1, total: 0, error: 0, warn: 0, info: 0, other: 0 },
		]);
		expect(max).toBe(50);
		expect(svg.match(/class="chx-vol__seg"/g)).toHaveLength(2);
		expect(svg.indexOf('data-tone="error"')).toBeLessThan(svg.indexOf('data-tone="warn"'));
		expect(svg).toContain('height="40.00"');
	});
});

describe('searchFrom', () => {
	it('keeps the longest unmasked stretch of a signature', () => {
		expect(searchFrom('ContainerStatus for "<id>" failed')).toBe('ContainerStatus for');
		expect(
			searchFrom('N/N/N N:N:N ...ons/commit_status.go:N:CreateCommitStatus() [E] Failed to create commit status for job N: head commit is missing'),
		).toBe('CreateCommitStatus() [E] Failed to create commit status for');
		expect(
			searchFrom('collecting metrics for <id> | error: read <path>: no such device'),
		).toBe('collecting metrics for');
		expect(searchFrom('ttrpc: received message on inactive stream')).toBe(
			'ttrpc: received message on inactive stream',
		);
	});
});

describe('volumeCeiling', () => {
	const mk = (totals: number[]) => totals.map((t, i) => ({ at: i, total: t, error: 0, warn: t, info: 0, other: 0 }));

	it('follows the peak when the load is even', () => {
		expect(volumeCeiling(mk([60, 70, 80, 75, 72, 90, 85, 66, 71, 74]))).toEqual({ max: 100, clipped: false });
	});

	it('cuts a burst that would flatten the rest', () => {
		const usual = Array.from({ length: 20 }, (_, i) => 60 + (i % 5) * 6);
		const v = volumeCeiling(mk([...usual.slice(0, 10), 3000, ...usual.slice(10), 2900]));
		expect(v.clipped).toBe(true);
		expect(v.max).toBe(200);
	});

	it('draws a cut bar no taller than the frame and marks it', () => {
		const { svg } = volumeSvg(mk([...Array.from({ length: 20 }, () => 70), 3000]));
		expect(svg).toContain('data-cut');
		expect(svg).toContain('chx-vol__cut');
		expect(svg).not.toMatch(/y="-/);
	});
});

describe('change and trend', () => {
	it('says how a figure moved against the window before', () => {
		expect(delta(150, 100, '6h')).toEqual({ text: '+50% vs previous 6h', dir: 'up' });
		expect(delta(50, 100, '6h')).toEqual({ text: '−50% vs previous 6h', dir: 'down' });
		expect(delta(7, 0, '1h')).toEqual({ text: 'none the previous 1h', dir: 'new' });
		expect(delta(100, 100, '1h')?.dir).toBe('flat');
		expect(delta(5, null, '1h')).toBeNull();
	});

	it('reads a trend from the first and last quarter', () => {
		expect(direction([1, 1, 1, 2, 2, 3, 4, 5, 6, 8, 9, 12])).toBe('rising');
		expect(direction([12, 9, 8, 6, 4, 3, 2, 2, 1, 1, 1, 1])).toBe('falling');
		expect(direction([5, 4, 6, 5, 5, 4, 6, 5, 5, 4, 6, 5])).toBe('steady');
		expect(direction([9, 8, 7, 3, 0, 0, 0, 0, 0, 0, 0, 0])).toBe('gone');
	});

	it('calls an error new only if it started inside the window', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		expect(isNew(now - 20 * 60_000, now, 360)).toBe(true);
		expect(isNew(now - 359 * 60_000, now, 360)).toBe(false);
		expect(isNew(Number.NaN, now, 360)).toBe(false);
	});

	it('badges a new, rising group and leaves one with no sighting or trend plain', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		const base = { pod_namespace: 'talos', service: 'cri', signature: 's', cnt: 9, first_seen: '', last_seen: '2026-11-20 11:59:00', trend: [], sample: 'x' };
		const html = errorGroupsHtml(
			[{ ...base, first_seen: '2026-11-20 11:40:00', trend: [0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 4] }],
			now,
			360,
		);
		expect(html).toContain('New, started 20m ago');
		expect(html).toContain('data-dir="rising"');
		expect(html).toContain('<svg class="chx-spark"');
		const old = errorGroupsHtml([base], now, 360);
		expect(old).not.toContain('chx-badge');
		expect(old).not.toContain('chx-trend');
	});

	it('round-trips a clicked bucket and the heartbeat choice', () => {
		const f = readFilters('?from=1795000000&to=1795000300&hb=1');
		expect(f).toMatchObject({ from: 1795000000, to: 1795000300, hb: true });
		expect(writeFilters(f)).toBe('?from=1795000000&to=1795000300&hb=1');
		expect(readFilters('?from=9&to=3')).toMatchObject({ from: 0, to: 0 });
	});
});

it('compares only while the window before is still inside retention', () => {
	expect(comparable(360)).toBe(true);
	expect(comparable(4320)).toBe(true);
	expect(comparable(10080)).toBe(false);
});
