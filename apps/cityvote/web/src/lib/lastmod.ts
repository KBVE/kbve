// When each page last changed, from the stories' own dates, for the sitemap.
import { existsSync, readdirSync, readFileSync } from 'node:fs';

const STORIES = new URL('../content/stories/', import.meta.url);

interface Dated {
	name: string;
	kind: string;
	topics: string[];
	changed: Date;
}

const field = (front: string, key: string) => front.match(new RegExp(`^${key}: *'?([^'\\n]*)'?$`, 'm'))?.[1]?.trim();

function read(dir: URL): Dated[] {
	if (!existsSync(dir)) return [];
	return readdirSync(dir)
		.filter((f) => f.endsWith('.mdx'))
		.flatMap((f) => {
			const front = readFileSync(new URL(f, dir), 'utf8').match(/^---\n([\s\S]*?)\n---\n/)?.[1] ?? '';
			if (field(front, 'draft') === 'true' || field(front, 'sample') === 'true' || /^rejected:/m.test(front)) return [];
			const dates = [field(front, 'published'), field(front, 'updated'), ...[...front.matchAll(/^\s+- date: *'?([0-9-]+)/gm)].map((m) => m[1])]
				.filter((d): d is string => !!d)
				.map((d) => new Date(d))
				.filter((d) => !Number.isNaN(d.getTime()));
			if (!dates.length) return [];
			return [
				{
					name: f.replace(/\.mdx$/, ''),
					kind: field(front, 'kind') ?? 'news',
					topics: (field(front, 'topics') ?? '').replace(/[[\]]/g, '').split(',').map((t) => t.trim()).filter(Boolean),
					changed: new Date(Math.max(...dates.map((d) => d.getTime()))),
				},
			];
		});
}

const newest = (stories: Dated[]) => (stories.length ? new Date(Math.max(...stories.map((s) => s.changed.getTime()))) : undefined);

/** `path` → last change, for every page whose content is stories. */
export function lastmods(): Map<string, Date> {
	const out = new Map<string, Date>();
	const put = (path: string, d: Date | undefined) => d && out.set(path, d);
	for (const [prefix, dir] of [['', STORIES], ['/es', new URL('es/', STORIES)]] as const) {
		const stories = read(dir);
		for (const s of stories) put(`${prefix}/stories/${s.name}/`, s.changed);
		put(`${prefix}/`, newest(stories.filter((s) => s.kind !== 'satire')));
		for (const kind of new Set(stories.map((s) => s.kind))) put(`${prefix}/${kind}/`, newest(stories.filter((s) => s.kind === kind)));
		for (const t of new Set(stories.flatMap((s) => s.topics))) put(`${prefix}/topics/${t}/`, newest(stories.filter((s) => s.kind !== 'satire' && s.topics.includes(t))));
	}
	return out;
}
