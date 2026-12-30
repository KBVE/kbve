import { byline } from '@kbve/astro/seo';
import { publishedStories, type Story } from './stories';
import type { Lang } from './i18n';

export interface Person {
	handle: string;
	url: string;
	wrote: Story[];
	reviewed: Story[];
}

const handleOf = (name: string | undefined) => (name?.startsWith('@') ? name.slice(1) : undefined);

/** Everyone with a KBVE account who wrote or signed off a story in this language, most stories first. */
export async function people(l: Lang): Promise<Person[]> {
	const found = new Map<string, Person>();
	const get = (handle: string) => {
		let p = found.get(handle);
		if (!p) found.set(handle, (p = { handle, url: byline(`@${handle}`).url!, wrote: [], reviewed: [] }));
		return p;
	};
	for (const s of await publishedStories(l)) {
		for (const a of s.data.authors) {
			const h = handleOf(a.name);
			if (h) get(h).wrote.push(s);
		}
		const r = handleOf(s.data.reviewed_by);
		if (r) get(r).reviewed.push(s);
	}
	return [...found.values()].sort((a, b) => b.wrote.length + b.reviewed.length - (a.wrote.length + a.reviewed.length) || a.handle.localeCompare(b.handle));
}
