import { threadPost, type ThreadPost } from '@kbve/astro/forum';
import type { Story } from './stories';

// Who posts a story whose byline names no KBVE account.
const DEFAULT_POSTER = 'h0lybyte';

export const SPACES = ['civics', 'markets', 'tech', 'lounge'] as const;

/** A story's entry in forum.json; undefined for a story without a thread. */
export function storyThread(story: Story, site: URL): ThreadPost | undefined {
	const d = story.data;
	if (!d.forum || !d.ulid) return undefined;
	const author = d.authors.find((a) => a.name.startsWith('@'));
	return threadPost({
		poster: author?.name.slice(1) ?? DEFAULT_POSTER,
		id: d.ulid,
		space: d.forum.space,
		also_in: d.forum.also_in,
		title: d.title,
		description: d.description,
		summary: d.summary,
		markdown: story.body,
		url: new URL(`/stories/${story.id}/`, site).href,
		linkText: 'Read the story on CityVote',
		label: { news: undefined, opinion: 'Opinion.', satire: 'Satire. None of it happened.' }[d.kind],
		tags: ['cityvote', d.kind, ...d.topics],
	});
}
