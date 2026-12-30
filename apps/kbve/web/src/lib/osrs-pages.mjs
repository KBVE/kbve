import { readdirSync, readFileSync } from 'node:fs';
import { parseFrontmatter } from '@astrojs/markdown-remark';
import { isNoindexOsrsItem, NOINDEX_OSRS_STUBS } from './osrs-tier.mjs';
import { buildUsedInIndex } from './osrs-used-in.mjs';

/** Every item page in docs/osrs; `item` is its `osrs:` block, unvalidated. */
export function readOsrsPages() {
	const dir = new URL('../../../../../docs/osrs/', import.meta.url);
	return readdirSync(dir)
		.filter((name) => name.endsWith('.mdx'))
		.map((name) => ({
			path: `/osrs/${name.slice(0, -'.mdx'.length)}/`,
			item: parseFrontmatter(readFileSync(new URL(name, dir), 'utf8'))
				.frontmatter.osrs,
		}))
		.filter(({ item }) => item);
}

/** @param {{ item: any }[]} pages */
export function usedInIndexOf(pages) {
	return buildUsedInIndex(pages.map(({ item }) => item));
}

/** @type {Set<string> | undefined} */
let stubs;

/**
 * Whether Head.astro marks the page at this path noindex as a STUB.
 *
 * @param {string} pathname
 */
export function isNoindexOsrsPath(pathname, enabled = NOINDEX_OSRS_STUBS) {
	if (!enabled || !pathname.startsWith('/osrs/')) return false;
	if (!stubs) {
		const pages = readOsrsPages();
		const usedIn = usedInIndexOf(pages);
		stubs = new Set(
			pages
				.filter(({ item }) => isNoindexOsrsItem(item, usedIn, true))
				.map(({ path }) => path),
		);
	}
	return stubs.has(pathname.endsWith('/') ? pathname : `${pathname}/`);
}
