/**
 * Build-time forum feed. Fetched once per `astro build` and shared by every
 * page that links its discussion; `lib/forum-live.ts` brings an open page up to
 * date. Falls back to no threads when the upstream is unreachable.
 */

export interface ForumThreadTag {
	slug: string;
	name: string;
}

export interface ForumThread {
	id: string;
	slug: string | null;
	title: string;
	comment_count: number;
	created_at: string;
	last_activity_at: string;
	/** `id` is left out of what a page bakes. */
	space: { id?: string; slug: string; name: string };
	tags: ForumThreadTag[];
}

const MAX_PAGES = 10;

let pending: Promise<ForumThread[]> | null = null;

async function fetchFeed(): Promise<ForumThread[]> {
	// Read here, not at the top: the browser imports this module too.
	const source =
		process.env.KBVE_FORUM_FEED_API ?? 'https://kbve.com/api/v1/forum/feed';
	const threads: ForumThread[] = [];
	let cursor: string | null = null;
	try {
		for (let page = 0; page < MAX_PAGES; page++) {
			const url = new URL(source);
			url.searchParams.set('sort', 'new');
			if (cursor) url.searchParams.set('cursor', cursor);
			const res = await fetch(url, {
				signal: AbortSignal.timeout(5000),
				headers: { accept: 'application/json' },
			});
			if (!res.ok) throw new Error(`upstream ${res.status}`);
			const data = (await res.json()) as {
				threads?: ForumThread[];
				next?: string | null;
			};
			threads.push(...(data.threads ?? []));
			cursor = data.next ?? null;
			if (!cursor) break;
		}
	} catch (err) {
		console.warn(
			`[forum-threads] ${source} unreachable, using what was read:`,
			err instanceof Error ? err.message : err,
		);
	}
	return threads;
}

export const getForumThreads = (): Promise<ForumThread[]> =>
	(pending ??= fetchFeed());

export const tagSlug = (tag: string): string =>
	tag
		.trim()
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-+|-+$/g, '');

/** A page's candidate tags: its slug, then its own tags, then its section. */
export const pageTags = (pathname: string, tags: string[] = []): string[] => {
	const segments = pathname.split('/').filter(Boolean);
	const own = [segments.at(-1) ?? '', ...tags, segments[0] ?? '']
		.map(tagSlug)
		.filter(Boolean);
	return [...new Set(own)];
};

export const threadHref = (thread: ForumThread): string =>
	`/forum/t/${thread.slug ?? thread.id}`;

/** The line under a thread's title, the same baked and live. */
export const threadMeta = (thread: ForumThread): string => {
	const n = thread.comment_count;
	const when = new Date(thread.last_activity_at).toLocaleDateString('en-US', {
		month: 'short',
		day: 'numeric',
		year: 'numeric',
		timeZone: 'UTC',
	});
	return `${thread.space.name} · ${n} ${n === 1 ? 'reply' : 'replies'} · ${when}`;
};

/** Threads sharing a tag with the page, best match first, then most recent. */
export const relatedThreads = (
	threads: ForumThread[],
	tags: string[],
	limit = 5,
): ForumThread[] => {
	const rank = (thread: ForumThread) => {
		const own = new Set(thread.tags.map((t) => t.slug));
		const hit = tags.findIndex((t) => own.has(t));
		return hit === -1 ? Infinity : hit;
	};
	return threads
		.map((thread) => ({ thread, rank: rank(thread) }))
		.filter(({ rank }) => rank !== Infinity)
		.sort(
			(a, b) =>
				a.rank - b.rank ||
				b.thread.last_activity_at.localeCompare(a.thread.last_activity_at),
		)
		.slice(0, limit)
		.map(({ thread }) => thread);
};

/** The first of the page's tags the forum has threads under, if any. */
export const forumTag = (
	threads: ForumThread[],
	tags: string[],
): string | undefined => {
	const known = new Set(threads.flatMap((t) => t.tags.map((x) => x.slug)));
	return tags.find((t) => known.has(t));
};
