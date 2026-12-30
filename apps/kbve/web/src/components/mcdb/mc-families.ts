import { getCollection } from 'astro:content';
import { mobIndex } from './mc-mobs';
import {
	mcFamilies,
	nameSlug,
	type Family,
	type FamilyRecord,
} from './mcFamilies';

let cached: Promise<Family[]> | undefined;

/** Item families built from the item and block records, once per build. */
export function familyIndex(): Promise<Family[]> {
	cached ??= build();
	return cached;
}

async function build(): Promise<Family[]> {
	const entries = await getCollection('docs');
	const items = new Map<string, FamilyRecord>();
	const blocks = new Map<string, FamilyRecord>();
	const taken = new Set<string>();
	for (const entry of entries) {
		const page = entry.id.match(/^mc\/items\/([^/]+?)(?:\.mdx?)?$/)?.[1];
		if (page) taken.add(page);
		const data = entry.data as {
			mc_item?: Record<string, unknown>;
			mc_block?: Record<string, unknown>;
		};
		const raw = data.mc_item ?? data.mc_block;
		if (!raw) continue;
		const slug = String(raw.slug ?? '');
		const name = String(raw.display_name ?? '');
		if (!slug) continue;
		taken.add(slug);
		if (name) taken.add(nameSlug(name));
		const tier = data.mc_item ? 'items' : 'blocks';
		(data.mc_item ? items : blocks).set(slug, {
			slug,
			ref: String(raw.ref ?? slug.replace(/-/g, '_')),
			name: name || slug,
			category: data.mc_item ? String(raw.category ?? '') : 'block',
			href: `/mc/${tier}/${slug}/`,
		});
	}
	for (const mob of (await mobIndex()).mobs) {
		taken.add(mob.slug);
		for (const v of mob.variants ?? []) taken.add(v.slug);
	}
	const records = [...items.values()];
	for (const [slug, record] of blocks) {
		if (!items.has(slug)) records.push(record);
	}
	return mcFamilies(records, taken);
}
