import { getCollection } from 'astro:content';

export interface EnchantItem {
	ref: string;
	slug: string;
	display_name: string;
	category: string;
}

export interface EnchantEntry {
	ref: string;
	slug: string;
	display_name: string;
	weight: number;
	curse: boolean;
	treasure: boolean;
}

export interface EnchantIndex {
	enchants: Map<string, EnchantEntry>;
	itemsFor: Map<string, EnchantItem[]>;
}

let cached: Promise<EnchantIndex> | undefined;

/** Enchants by ref and the items that accept each; built once per build. */
export function enchantIndex(): Promise<EnchantIndex> {
	cached ??= build();
	return cached;
}

async function build(): Promise<EnchantIndex> {
	const entries = await getCollection('docs');
	const enchants = new Map<string, EnchantEntry>();
	const itemsFor = new Map<string, EnchantItem[]>();
	for (const entry of entries) {
		const data = entry.data as {
			mc_enchant?: Record<string, unknown>;
			mc_item?: Record<string, unknown>;
		};
		const e = data.mc_enchant;
		if (e && typeof e.ref === 'string') {
			enchants.set(e.ref, {
				ref: e.ref,
				slug: String(e.slug ?? e.ref.replace(/_/g, '-')),
				display_name: String(e.display_name ?? e.ref),
				weight: Number(e.weight ?? 1),
				curse: Boolean(e.curse),
				treasure: Boolean(e.treasure),
			});
		}
		const item = data.mc_item;
		const allowed = (item?.enchants as { allowed?: unknown } | undefined)
			?.allowed;
		if (!item || typeof item.ref !== 'string' || !Array.isArray(allowed))
			continue;
		const row: EnchantItem = {
			ref: item.ref,
			slug: String(item.slug ?? item.ref.replace(/_/g, '-')),
			display_name: String(item.display_name ?? item.ref),
			category: String(item.category ?? 'misc'),
		};
		for (const ref of new Set(allowed.map(String))) {
			const list = itemsFor.get(ref) ?? [];
			list.push(row);
			itemsFor.set(ref, list);
		}
	}
	for (const list of itemsFor.values())
		list.sort((a, b) => a.display_name.localeCompare(b.display_name));
	return { enchants, itemsFor };
}

export type EnchantTier = 'common' | 'uncommon' | 'rare' | 'very-rare';

/** Vanilla's weight buckets: 10, 5, 2, 1. The records' `rarity` is flat. */
export function enchantTier(weight: number): EnchantTier {
	if (weight >= 10) return 'common';
	if (weight >= 5) return 'uncommon';
	if (weight >= 2) return 'rare';
	return 'very-rare';
}

const NUMERALS = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII', 'VIII', 'IX', 'X'];

export const roman = (n: number): string => NUMERALS[n - 1] ?? String(n);

export const enchantHref = (ref: string): string =>
	`/mc/enchants/${ref.replace(/_/g, '-')}/`;
