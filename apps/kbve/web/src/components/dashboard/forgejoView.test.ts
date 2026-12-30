import { describe, expect, it } from 'vitest';
import {
	ago,
	counts,
	filterRepos,
	latestHtml,
	repoRowHtml,
	sizeOf,
	storageHtml,
	summary,
	toRepo,
} from './forgejoView';

const NOW = Date.parse('2026-11-22T12:00:00Z');

const repo = (over: Record<string, unknown> = {}) =>
	toRepo({
		full_name: 'kbve/workspace',
		description: 'The monorepo',
		size: 2048,
		default_branch: 'main',
		updated_at: '2026-11-22T11:00:00Z',
		open_issues_count: 2,
		open_pr_counter: 1,
		html_url: 'https://git.kbve.com/kbve/workspace',
		...over,
	});

describe('toRepo', () => {
	it('keeps only an https link and zeroes junk counts', () => {
		const r = repo({ html_url: 'javascript:alert(1)', size: -4, open_pr_counter: 'x' });
		expect(r.url).toBe('');
		expect(r.sizeKb).toBe(0);
		expect(r.pulls).toBe(0);
	});
});

describe('summary', () => {
	it('sums open work and space, and counts the repos carrying it', () => {
		const s = summary([repo(), repo({ full_name: 'kbve/b', open_pr_counter: 0, private: true, mirror: true })]);
		expect(s).toMatchObject({ pulls: 1, issues: 4, sizeKb: 4096, priv: 1, mirrors: 1, pullRepos: 1, issueRepos: 2 });
	});
});

describe('filterRepos', () => {
	const list = [repo(), repo({ full_name: 'kbve/secret', private: true, description: '' }), repo({ full_name: 'old/thing', archived: true })];

	it('filters by kind and by text in name or description', () => {
		expect(filterRepos(list, 'private', '').map((r) => r.full)).toEqual(['kbve/secret']);
		expect(filterRepos(list, 'all', 'MONO').map((r) => r.full)).toEqual(['kbve/workspace', 'old/thing']);
		expect(filterRepos(list, 'archived', 'kbve')).toEqual([]);
	});

	it('counts every filter', () => {
		expect(counts(list)).toEqual({ all: 3, private: 1, public: 2, mirror: 0, archived: 1 });
	});
});

describe('sizeOf and ago', () => {
	it('reads KiB into the largest whole unit', () => {
		expect(sizeOf(0)).toBe('0 KB');
		expect(sizeOf(512)).toBe('512 KB');
		expect(sizeOf(1536)).toBe('1.5 MB');
		expect(sizeOf(300 * 1024 * 1024)).toBe('300 GB');
	});

	it('says how long ago', () => {
		expect(ago('2026-11-22T11:59:30Z', NOW)).toBe('just now');
		expect(ago('2026-11-22T11:00:00Z', NOW)).toBe('1 h ago');
		expect(ago('2026-11-19T12:00:00Z', NOW)).toBe('3 d ago');
		expect(ago('', NOW)).toBe('never');
	});
});

describe('markup', () => {
	it('escapes and links a repository row', () => {
		const html = repoRowHtml(repo({ description: '<b>x</b>', private: true }), NOW);
		expect(html).toContain('href="https://git.kbve.com/kbve/workspace"');
		expect(html).toContain('&lt;b&gt;x&lt;/b&gt;');
		expect(html).toContain('Private');
		expect(html).toContain('2 MB');
		expect(html).toContain('1 open PR, 2 open issues');
	});

	it('lists the newest first in the hero', () => {
		const html = latestHtml([repo({ full_name: 'a/old', updated_at: '2026-01-01T00:00:00Z' }), repo({ full_name: 'a/new' })], NOW);
		expect(html.indexOf('a/new')).toBeLessThan(html.indexOf('a/old'));
		expect(latestHtml([], NOW)).toContain('No repositories yet');
	});

	it('shares storage largest first and skips empty repos', () => {
		const html = storageHtml([repo({ full_name: 'a/small', size: 1024 }), repo({ full_name: 'a/big', size: 3072 }), repo({ full_name: 'a/none', size: 0 })]);
		expect(html.indexOf('a/big')).toBeLessThan(html.indexOf('a/small'));
		expect(html).toContain('75%');
		expect(html).not.toContain('a/none');
		expect(storageHtml([repo({ size: 0 })])).toBe('');
	});
});
