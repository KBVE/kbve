import { getCollection } from 'astro:content';
import { isIconTerm } from './page';
import type { IconTermData } from './icon';

export interface CatalogIndex {
	termCount: number;
	/** Category id to its page title, for categories that have a page. */
	categories: Map<string, string>;
	/** Lower-cased names carried by more than one term. */
	sharedNames: Set<string>;
}

// Every page's head asks; one scan answers all 1254 of them.
let cached: Promise<CatalogIndex> | undefined;

export function catalogIndex(): Promise<CatalogIndex> {
	cached ??= (async () => {
		const docs = await getCollection('docs');
		const categories = new Map<string, string>();
		const seen = new Map<string, number>();
		let termCount = 0;
		for (const entry of docs) {
			const slug = entry.id.replace(/\.mdx?$/, '');
			if (slug.startsWith('icons/category/')) {
				categories.set(slug.slice('icons/category/'.length), entry.data.title);
				continue;
			}
			const data = entry.data as IconTermData;
			if (!isIconTerm(slug, data)) continue;
			termCount++;
			const name = (data.name ?? entry.data.title).toLowerCase();
			seen.set(name, (seen.get(name) ?? 0) + 1);
		}
		const sharedNames = new Set(
			[...seen].filter(([, n]) => n > 1).map(([name]) => name),
		);
		return { termCount, categories, sharedNames };
	})();
	return cached;
}
