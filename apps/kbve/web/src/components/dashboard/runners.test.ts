// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { ListRunnersResponseSchema, type CiRunnerJob } from '@kbve/proto/ci_registry-schema';
import { POLL_MS, bindRunners } from './runnersBind';
import { hasRunner, jobRowHtml, jobRows, refLabel, runnerRowHtml, runnerState, since, tileValues } from './runnersView';
import { RequestError } from './sessionFetch';

const NOW = Date.parse('2026-12-25T02:00:00Z');
const k8s = { id: 1, name: 'k8s', status: 'online', paused: false, detail: { tags: ['kbve-k8s'], contacted_at: '' } };
const air = { id: 2, name: 'air', status: 'offline', paused: false, detail: { tags: ['macos'], contacted_at: '2026-12-25T00:00:00Z' } };
const job = (over: Partial<CiRunnerJob> = {}): CiRunnerJob => ({
	id: 5,
	name: 'kbve-web-test',
	ref: 'main',
	web_url: 'https://gitlab.com/x/-/jobs/5',
	tags: ['kbve-k8s'],
	since: '2026-12-25T01:40:00Z',
	...over,
});
const answer = { runners: [k8s, air], running: [job({ runner_id: 1 })], waiting: [job({ id: 6, tags: ['macos'] })], truncated: false };

describe('runner view', () => {
	it('says how long since, and nothing for a time it cannot read', () => {
		expect(since('2026-12-25T01:59:40Z', NOW)).toBe('under 1 min');
		expect(since('2026-12-25T01:40:00Z', NOW)).toBe('20 min');
		expect(since('2026-12-24T23:55:00Z', NOW)).toBe('2 h 5 min');
		expect(since('', NOW)).toBe('—');
	});

	it('shows a merge request by its number', () => {
		expect(refLabel('refs/merge-requests/1578/head')).toBe('!1578');
		expect(refLabel('main')).toBe('main');
	});

	it('tells idle, working, paused and gone apart', () => {
		expect(runnerState(k8s, 0).label).toBe('Idle');
		expect(runnerState(k8s, 2).label).toBe('2 jobs');
		expect(runnerState({ ...k8s, paused: true }, 0).label).toBe('Paused');
		expect(runnerState({ ...k8s, paused: true }, 1).label).toBe('1 job, then paused');
		expect(runnerState(air, 0)).toEqual({ label: 'Offline', tone: 'warn' });
		expect(runnerRowHtml(air, 0, NOW)).toContain('Last seen 2 h 0 min ago');
	});

	it('names a waiting job no online runner takes, unless a runner’s tags are unknown', () => {
		const mac = job({ tags: ['macos'] });
		expect(hasRunner(mac, [k8s, air])).toBe(false);
		expect(jobRowHtml(mac, [k8s, air], NOW)).toContain('No online runner takes this');
		expect(hasRunner(mac, [{ ...k8s, detail: undefined }])).toBe(true);
		expect(hasRunner(job(), [{ ...k8s, paused: true }])).toBe(false);
	});

	it('escapes names and links only to https', () => {
		const html = jobRowHtml(job({ name: '<img>', web_url: 'javascript:alert(1)' }), [], NOW);
		expect(html).not.toContain('<img>');
		expect(html).not.toContain('href');
	});

	it('counts, and marks a page GitLab cut short', () => {
		const t = tileValues({ ...answer, truncated: true }, NOW);
		expect(t.online.value).toBe('1/2');
		expect(t.running.value).toBe('1+');
		expect(t.longest).toEqual({ value: '20 min', tone: 'warn' });
		expect(tileValues(null, NOW).waiting.value).toBe('—');
		expect(jobRows(Array.from({ length: 33 }, () => job()), [], NOW)).toContain('and 3 more');
	});
});

describe('bindRunners', () => {
	const flush = () => vi.advanceTimersByTimeAsync(0);
	const page = () => {
		document.body.innerHTML = `<section data-runners><span data-rn-updated></span><button data-rn-refresh></button>
			<div data-rn-tile="online"><span data-v></span></div>
			<ul data-rn-list></ul><p data-rn-list-empty></p>
			<ul data-rn-running></ul><p data-rn-running-empty></p>
			<ul data-rn-waiting></ul><p data-rn-waiting-empty></p></section>`;
		return document.querySelector<HTMLElement>('[data-runners]')!;
	};
	const signIn = () => $auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	const text = (root: HTMLElement, sel: string) => root.querySelector(sel)!.textContent;

	beforeEach(() => {
		vi.useFakeTimers();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});
	afterEach(() => vi.useRealTimers());

	it('fills the lists, and keeps them through a failed poll', async () => {
		const root = page();
		const list = vi.fn(async () => ListRunnersResponseSchema.parse(answer));
		const off = bindRunners(root, { token: async () => 't', list }, async () => {});
		signIn();
		await flush();
		expect(root.dataset['rnView']).toBe('ready');
		expect(text(root, '[data-rn-tile="online"] [data-v]')).toBe('1/2');
		expect(root.querySelectorAll('[data-rn-list] li')).toHaveLength(2);
		expect(text(root, '[data-rn-running]')).toContain('kbve-web-test');
		list.mockRejectedValueOnce(new RequestError('GitLab read failed', 502));
		await vi.advanceTimersByTimeAsync(POLL_MS);
		expect(text(root, '[data-rn-updated]')).toBe('Update failed');
		expect(root.querySelectorAll('[data-rn-list] li')).toHaveLength(2);
		await vi.advanceTimersByTimeAsync(POLL_MS);
		expect(text(root, '[data-rn-updated]')).toContain('Updated');
		off();
		await vi.advanceTimersByTimeAsync(POLL_MS * 3);
		expect(list).toHaveBeenCalledTimes(3);
	});

	it('shows the staff gate when refused, and stops asking', async () => {
		const root = page();
		const list = vi.fn(async () => Promise.reject(new RequestError('no', 403)));
		const off = bindRunners(root, { token: async () => 't', list }, async () => {});
		signIn();
		await flush();
		expect(root.dataset['rnView']).toBe('forbidden');
		await vi.advanceTimersByTimeAsync(POLL_MS * 2);
		expect(list).toHaveBeenCalledTimes(1);
		off();
	});
});
