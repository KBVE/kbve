// Client-side itemdb lookup. The canonical data is the MDX-sourced itemdb,
// bundled at build as `@kbve/itemdb-data` (kbve-registry's itemdb, see registry-data.ts) so
// the HUD shows names/rarity/sprite instead of raw refs with no network round
// trip. `key` indexes the generated sprite atlas (frame == key). SoT stays the
// itemdb — nothing here is hand-maintained.

import itemdb from '@kbve/itemdb-data';

export interface ItemMeta {
	ref: string;
	name: string;
	key: number;
	emoji?: string;
	img?: string;
	rarity?: string;
	consumable?: boolean;
	/** True when the item has real atlas art (not the "?" placeholder slot). The
	 * item codex shows only these. */
	hasImg?: boolean;
}

const RARITY_COLOR: Record<string, string> = {
	common: '#cbd5e1',
	uncommon: '#4ade80',
	rare: '#60a5fa',
	epic: '#c084fc',
	legendary: '#fbbf24',
	mythic: '#f87171',
};

export function rarityColor(rarity?: string): string {
	return (rarity && RARITY_COLOR[rarity.toLowerCase()]) || '#cbd5e1';
}

let cache: Map<string, ItemMeta> | null = null;

function buildItemMeta(): Map<string, ItemMeta> {
	const map = new Map<string, ItemMeta>();
	const items = (itemdb as { items?: any[] }).items ?? [];
	for (const it of items) {
		if (!it?.ref) continue;
		map.set(it.ref, {
			ref: it.ref,
			name: it.name ?? it.ref,
			key: it.key ?? 0,
			emoji: it.emoji,
			img: it.img,
			rarity: it.rarity?.replace(/^RARITY_/, '').toLowerCase(),
			consumable: it.consumable,
			hasImg: it.img_present === true,
		});
	}
	return map;
}

/** Resolve the itemdb map (built once from the bundled data). */
export function loadItemMeta(): Promise<Map<string, ItemMeta>> {
	if (!cache) cache = buildItemMeta();
	return Promise.resolve(cache);
}

/** Atlas slot for an item ref (0 = none). Sync — for Phaser sprite creation. */
export function itemKey(ref: string | null): number {
	if (!ref) return 0;
	if (!cache) cache = buildItemMeta();
	return cache.get(ref)?.key ?? 0;
}
