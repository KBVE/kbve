import { describe, expect, it } from 'vitest';
import { cardView } from './cards';
import { FEED_MAX_AGE_MS, FEED_MAX_SKEW_MS, feedAge, feedAgeText, feedStatus } from './feedAge';
import {
	RELEASES_FEED,
	SECURITY_FEED,
	fetchReleasesSummary,
	fetchSecuritySummary,
	releasesStatus,
	securityStatus,
} from './feeds';

const NOW = Date.parse('2026-12-23T19:00:00Z');
const DAY = 24 * 60 * 60 * 1000;
const ago = (ms: number) => new Date(NOW - ms).toISOString();
const answering = (body: unknown, status = 200) => {
	const asked: string[] = [];
	const get = async (path: string) => {
		asked.push(path);
		return Response.json(body, { status });
	};
	return { asked, get };
};
const values = (id: 'security' | 'releases', data: object | null) =>
	cardView(id, 'ok', data as never).metrics.map((m) => m.value);

describe('a feed\'s age', () => {
	it('is stale two days past its week, and when it cannot be told', () => {
		expect(feedStatus(ago(FEED_MAX_AGE_MS), NOW)).toBe('ok');
		expect(feedStatus(ago(FEED_MAX_AGE_MS + 1), NOW)).toBe('stale');
		expect(feedStatus('', NOW)).toBe('stale');
		expect(feedStatus(undefined, NOW)).toBe('stale');
	});

	it('is stale and of unknown age when dated past a little clock skew', () => {
		expect(feedStatus(ago(-FEED_MAX_SKEW_MS), NOW)).toBe('ok');
		expect(feedAge(ago(-FEED_MAX_SKEW_MS), NOW)).toBe('<1h');
		for (const at of [ago(-FEED_MAX_SKEW_MS - 1), '2027-06-01T00:00:00Z']) {
			expect(feedStatus(at, NOW)).toBe('stale');
			expect(feedAgeText(at, NOW)).toBe('Age unknown');
		}
	});

	it('reads as hours, then days', () => {
		expect(feedAge(ago(10 * 60 * 1000), NOW)).toBe('<1h');
		expect(feedAge(ago(5 * 3.6e6), NOW)).toBe('5h');
		expect(feedAge(ago(51 * DAY), NOW)).toBe('51d');
		expect(feedAge('', NOW)).toBeNull();
	});

	it('is told with the card, and says when a run was missed', () => {
		expect(feedAgeText(ago(5 * DAY), NOW)).toBe('Updated 5d ago');
		expect(feedAgeText('2026-12-14T06:11:13Z', NOW)).toBe('Updated 9d ago, overdue');
		expect(feedAgeText('', NOW)).toBe('Age unknown');
	});
});

describe('the Security feed', () => {
	const summary = { critical: 0, high: 1, medium: 21, low: 2, info: 29 };

	it('gives the card its counts', async () => {
		const { asked, get } = answering({ generated_at: ago(DAY), summary });
		const s = (await fetchSecuritySummary(get))!;
		expect(asked).toEqual([SECURITY_FEED]);
		expect(values('security', s)).toEqual([0, 1, 21, 53]);
		expect(securityStatus(s, NOW)).toBe('ok');
	});

	it('has a dash for a count left out, and no total made of the rest', async () => {
		const { get } = answering({ generated_at: ago(DAY), summary: { high: 0, medium: null } });
		const s = (await fetchSecuritySummary(get))!;
		expect(values('security', s)).toEqual(['—', 0, '—', '—']);
		expect(securityStatus(s, NOW)).toBe('unavailable');
	});

	it('is unavailable without a high count, unless a critical one is known', async () => {
		const read = async (critical: number) =>
			securityStatus(
				(await fetchSecuritySummary(
					answering({ generated_at: ago(DAY), summary: { critical, medium: 0 } }).get,
				))!,
				NOW,
			);
		expect(await read(0)).toBe('unavailable');
		expect(await read(2)).toBe('degraded');
	});

	it('lets a critical finding outrank the age of the scan', async () => {
		const read = async (critical: number, age: number) =>
			securityStatus(
				(await fetchSecuritySummary(
					answering({ generated_at: ago(age), summary: { ...summary, critical } }).get,
				))!,
				NOW,
			);
		expect(await read(3, 51 * DAY)).toBe('degraded');
		expect(await read(0, 51 * DAY)).toBe('stale');
	});
});

describe('the Releases feed', () => {
	it('gives the card its counts', async () => {
		const { asked, get } = answering({
			generated_at: ago(DAY),
			total: 110,
			waiting: 27,
			summary: { 'tag-pending': 2, 'changes-unreleased': 25, 'manifest-behind': 0 },
			rows: [{ project: 'a', lanes: ['npm'], manifest: null, released: null, commits_since: null, state: 'no-version' }],
		});
		const r = (await fetchReleasesSummary(get))!;
		expect(asked).toEqual([RELEASES_FEED]);
		expect(values('releases', r)).toEqual([110, 27, 2, 25]);
		expect(r.behind).toBe(0);
		expect(releasesStatus(r, NOW)).toBe('ok');
		expect(releasesStatus({ ...r, generated_at: ago(10 * DAY) }, NOW)).toBe('stale');
	});

	it('has a dash for a count left out', async () => {
		const { get } = answering({ generated_at: ago(DAY), summary: { 'tag-pending': 0 } });
		const r = (await fetchReleasesSummary(get))!;
		expect(values('releases', r)).toEqual(['—', '—', 0, '—']);
		expect(releasesStatus(r, NOW)).toBe('unavailable');
	});
});

describe.each([
	['Security', fetchSecuritySummary],
	['Releases', fetchReleasesSummary],
])('no %s card is made', (_name, fetchSummary) => {
	it.each<[string, unknown, number]>([
		['a refusal', { summary: { critical: 0 }, total: 0 }, 403],
		['no upstream', {}, 503],
		['an answer without counts', { generated_at: '2026-12-14T06:11:13Z' }, 200],
		['a count that is not one', { summary: { critical: '0' }, total: '0' }, 200],
		['something else entirely', [], 200],
	])('from %s', async (_what, body, status) => {
		expect(await fetchSummary(answering(body, status).get)).toBeNull();
	});

	it('from no answer', async () => {
		expect(await fetchSummary(() => Promise.reject(new Error('offline')))).toBeNull();
	});
});
