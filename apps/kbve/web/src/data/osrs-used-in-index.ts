/**
 * Reverse "Used In" index, built once per build from every item's recipes.
 *
 * Each OSRS item's `recipes[]` frontmatter lists recipes that involve the
 * item — usually producing it, but also consuming it as a material. This
 * module scans the entire docs collection, indexes every recipe by each
 * material's slug, and exposes a lookup keyed by ingredient slug.
 *
 * Used by OSRSItemPanel as a fallback when an item has no hand-authored
 * `used_in:` frontmatter, so the "Used in production" table populates
 * automatically across the whole itemdb.
 */
import { getCollection } from 'astro:content';
import { buildUsedInIndex } from '@/lib/osrs-used-in.mjs';
import type { OSRSExtended, OSRSUsedIn } from '@/data/schema';

type UsedInIndex = Map<string, OSRSUsedIn[]>;

let _index: UsedInIndex | null = null;
let _building: Promise<UsedInIndex> | null = null;

export async function getUsedInIndex(): Promise<UsedInIndex> {
	if (_index) return _index;
	if (_building) return _building;
	_building = build();
	_index = await _building;
	_building = null;
	return _index;
}

async function build(): Promise<UsedInIndex> {
	const docs = await getCollection('docs');
	return buildUsedInIndex(
		docs.flatMap(
			(entry) => (entry.data as { osrs?: OSRSExtended }).osrs ?? [],
		),
	);
}

export function lookupUsedIn(
	index: UsedInIndex,
	slug: string,
): OSRSUsedIn[] | undefined {
	return index.get(slug);
}
