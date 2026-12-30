import { describe, it, expect } from 'vitest';
import {
	forumTag,
	pageTags,
	relatedThreads,
	threadHref,
	threadMeta,
	type ForumThread,
} from './forum-threads';

const thread = (
	id: string,
	tags: string[],
	at: string,
	slug: string | null = null,
): ForumThread => ({
	id,
	slug,
	title: id,
	comment_count: 0,
	created_at: at,
	last_activity_at: at,
	space: { slug: 'general', name: 'General' },
	tags: tags.map((t) => ({ slug: t, name: t })),
});

describe('forum-threads', () => {
	it('reads a page as its slug, then its own tags, then its section', () => {
		expect(pageTags('/project/rareicon/', ['Game', 'rareicon'])).toEqual([
			'rareicon',
			'game',
			'project',
		]);
		expect(pageTags('/stock/aapl/')).toEqual(['aapl', 'stock']);
	});

	it('ranks a thread on the page itself above one on its section', () => {
		const threads = [
			thread('section', ['application'], '2026-11-03'),
			thread('older', ['docker'], '2026-11-01'),
			thread('newer', ['docker'], '2026-11-02'),
			thread('elsewhere', ['rareicon'], '2026-11-04'),
		];
		expect(
			relatedThreads(threads, ['docker', 'application']).map((t) => t.id),
		).toEqual(['newer', 'older', 'section']);
	});

	it('names the forum tag a page can browse, if the forum has one', () => {
		const threads = [thread('a', ['application'], '2026-11-01')];
		expect(forumTag(threads, ['docker', 'application'])).toBe(
			'application',
		);
		expect(forumTag(threads, ['aapl', 'stock'])).toBeUndefined();
	});

	it('links a thread by its slug, else its id', () => {
		expect(threadHref(thread('x1', [], '', 'hello'))).toBe('/forum/t/hello');
		expect(threadHref(thread('x1', [], ''))).toBe('/forum/t/x1');
	});

	it('dates a thread in UTC, so the browser writes what the build did', () => {
		const t = thread('x', [], '2026-11-01T00:30:00+00:00');
		expect(threadMeta(t)).toBe('General · 0 replies · Nov 1, 2026');
		expect(threadMeta({ ...t, comment_count: 1 })).toContain('· 1 reply ·');
	});
});
