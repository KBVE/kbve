import { describe, expect, it, vi } from 'vitest';
import type { DashGet } from './client';
import {
	GROUPS_LIMIT,
	TelemetryAuthError,
	fetchGroups,
	fetchPerfByRenderer,
	fetchTelemetrySummary,
	rate,
	shapeVitals,
} from './telemetry';

describe('vitals', () => {
	it('rates each reading on Google’s bands', () => {
		expect(rate('lcp', 2400)).toBe('good');
		expect(rate('lcp', 3000)).toBe('ni');
		expect(rate('lcp', 4100)).toBe('poor');
		expect(rate('cls', 0.05)).toBe('good');
		expect(rate('cls', 0.3)).toBe('poor');
		expect(rate('inp', 200)).toBe('good');
	});

	it('weights projects by their samples and leaves silent metrics out', () => {
		const v = shapeVitals(
			[
				{ project: 'a', metric: 'lcp', samples: '300', sessions: '1', p50: '1000', p75: '2000', p95: '4000', renderer: null, first_seen: '', last_seen: '' },
				{ project: 'b', metric: 'lcp', samples: '100', sessions: '1', p50: '2000', p75: '6000', p95: '8000', renderer: null, first_seen: '', last_seen: '' },
			],
			null,
		);
		expect(v).toHaveLength(1);
		expect(v[0].p75).toBe(3000);
		expect(v[0].rating).toBe('ni');
		expect(shapeVitals([{ project: 'a', metric: 'lcp', samples: '1', sessions: '1', p50: '1', p75: '1', p95: '1', renderer: null, first_seen: '', last_seen: '' }], ['b'])).toEqual([]);
	});
});

const vital = {
	project: 'astro-kbve', metric: 'lcp', renderer: null, samples: '4', sessions: '1',
	p50: '1', p75: '1200', p95: '3', first_seen: '', last_seen: '',
};
const issue = {
	project: 'astro-kbve', fingerprint: 'f', error_type: '', sample_message: '',
	events: '2', sessions: '1', first_seen: '', last_seen: '',
};
const answers =
	(groups: object[], perf: object[]): DashGet =>
	async (path) =>
		Response.json(path.startsWith('/api/v1/groups?') ? { groups } : { perf });

describe('the metrics reads', () => {
	it('ask the metrics service\'s own paths through the caller\'s client', async () => {
		const get = vi.fn<DashGet>(answers([issue], [vital]));
		const signal = new AbortController().signal;
		expect(await fetchGroups(get, 24, signal)).toHaveLength(1);
		await fetchPerfByRenderer(get, 168, 'rareicon');
		expect(get.mock.calls).toEqual([
			['/api/v1/groups?since_hours=24&limit=200', { signal }],
			['/api/v1/perf?since_hours=168&project=rareicon&by=renderer&limit=100', { signal: undefined }],
		]);
	});

	it.each([401, 403] as const)('a %i is a refusal, not an outage', async (status) => {
		const refused = fetchGroups(async () => new Response('', { status }), 24);
		await expect(refused).rejects.toBeInstanceOf(TelemetryAuthError);
		await expect(refused).rejects.toMatchObject({ status });
	});
});

describe('the Frontend health summary', () => {
	it('shows no issues as zero while page views arrive, and no samples as null', async () => {
		expect(await fetchTelemetrySummary(answers([], [vital]))).toEqual({
			issues: 0, events: 0, capped: false, lcp: 1200, inp: null,
		});
	});

	it('says when the answer was as long as was asked for', async () => {
		const s = await fetchTelemetrySummary(answers(Array(GROUPS_LIMIT).fill(issue), [vital]));
		expect(s).toMatchObject({ issues: 200, events: 400, capped: true });
	});

	it('is null when a day brought neither an error nor a page view', async () => {
		expect(await fetchTelemetrySummary(answers([], []))).toBeNull();
	});

	it.each([
		['one read is refused', async (path: string) =>
			path.startsWith('/api/v1/perf') ? new Response('', { status: 502 }) : Response.json({ groups: [] })],
		['no answer comes', async () => { throw new Error('offline'); }],
		['the answer has another shape', async () => Response.json({})],
	])('is null, not zeros, when %s', async (_name, get) => {
		expect(await fetchTelemetrySummary(get as DashGet)).toBeNull();
	});
});
