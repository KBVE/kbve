import { getCollection, type CollectionEntry } from 'astro:content';
import { localPath, longDate, type Lang } from './i18n';
import { translationProblem } from './translation';
import { updatedProblem } from './corrections';

export type Story = CollectionEntry<'stories'>;

const latest = (dates: Date[]) => new Date(Math.max(...dates.map((d) => d.getTime())));

export const lastNews = (s: Story) => latest([s.data.published, ...s.data.updates.map((u) => u.date)]);

export const storyLang = (s: Story): Lang => (s.data.lang as Lang | undefined) ?? 'en';

/** The address slug, the same in every language. */
export const storySlug = (s: Story) => s.id.replace(/^[a-z]{2}\//, '');

export const storyPath = (s: Story) => localPath(storyLang(s), `/stories/${storySlug(s)}/`);

/** When the page last changed, for news or a correction; undefined if never. */
export function lastChanged(s: Story): Date | undefined {
	const dates = [s.data.updated, ...s.data.updates.map((u) => u.date)].filter((d): d is Date => d !== undefined);
	return dates.length ? latest(dates) : undefined;
}

/** Newest first; an update's id counts from the oldest, so a link to it holds. */
export const storyUpdates = (s: Story) =>
	[...s.data.updates]
		.sort((a, b) => a.date.getTime() - b.date.getTime())
		.map((u, i) => ({ ...u, id: `update-${i + 1}` }))
		.reverse();

let every: Promise<Story[]> | undefined;

function load(): Promise<Story[]> {
	return (every ??= getCollection('stories').then((all) => {
		const shown = all.filter((s) => !s.data.rejected && (import.meta.env.DEV || !(s.data.sample || s.data.draft)));
		const originals = shown.filter((s) => !s.data.original);
		const ulids = originals.map((s) => s.data.ulid);
		if (new Set(ulids).size !== ulids.length) throw new Error('two stories share a ulid');
		for (const s of shown) {
			const unexplained = updatedProblem(s.data.updated, s.body ?? '');
			if (unexplained) throw new Error(`${s.id}: ${unexplained}`);
			const prefix = s.id.match(/^([a-z]{2})\//)?.[1];
			if ((prefix ?? 'en') !== storyLang(s)) throw new Error(`${s.id}: a story in ${storyLang(s)} lives in content/stories/${storyLang(s)}/`);
			if (!s.data.original) continue;
			const original = originals.find((o) => o.id === s.data.original);
			if (!original) throw new Error(`${s.id}: it translates "${s.data.original}", which is not a published story`);
			if (storySlug(s) !== original.id) throw new Error(`${s.id}: a translation takes its original's slug, ${original.id}`);
			const problem = translationProblem(original, s);
			if (problem) throw new Error(`${s.id}: ${problem}`);
		}
		return shown.sort((a, b) => lastNews(b).getTime() - lastNews(a).getTime());
	}));
}

export async function publishedStories(l: Lang = 'en'): Promise<Story[]> {
	return (await load()).filter((s) => storyLang(s) === l);
}

/** The story a translation was made from, or the story itself. */
export async function originalOf(s: Story): Promise<Story> {
	if (!s.data.original) return s;
	return (await load()).find((o) => o.id === s.data.original)!;
}

/** Every language the story is published in, with its path. */
export async function versionsOf(s: Story): Promise<{ lang: Lang; path: string }[]> {
	const root = await originalOf(s);
	return (await load()).filter((x) => x === root || x.data.original === root.id).map((x) => ({ lang: storyLang(x), path: storyPath(x) }));
}

export const storyDate = longDate;

// Satire is kept to its own section so a topic or the front page is never
// mistaken for it.
export const notSatire = (s: Story) => s.data.kind !== 'satire';
