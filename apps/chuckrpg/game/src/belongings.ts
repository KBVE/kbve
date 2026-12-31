import { dice } from './dungeon';
import type { Kind } from './figures';
import { ARROW, BOW, PHOTO, Pack, kind, slot, type Ref } from './pack';
import { PRINTS } from './polaroid';
import { KEEPS, first, rival } from './rival';
import { npcdb } from './rows';

/** How many cells across and down what the dead had on them is laid out in. */
export const ON = { width: 5, height: 4 };
const GEAR: Ref[] = ['leather-vest', 'leather-boots', 'leather-gloves', 'ranger-hood', 'buckler', 'wooden-shield', 'red-jacket', 'green-jacket', 'blue-trousers', 'green-trousers', 'leather-shoes', 'bycocket', 'hooded-cloak', 'long-cloak'];
/** What a bandit goes about in, every one in something. */
const CLOTHES: Ref[][] = [
	['blue-trousers', 'green-trousers', 'red-trousers', 'yellow-trousers'],
	['blue-jacket', 'green-jacket', 'red-jacket', 'yellow-jacket'],
	['leather-shoes'],
];
const OLD: Ref[] = ['iron-gauntlets', 'round-shield', 'chain-mail', 'chain-coif', 'chain-leggings', 'chain-gauntlets', 'chain-boots', 'vanguard-helm', 'vanguard-greaves', 'vanguard-sabatons'];
type Dead = Kind | 'timber-wolf';
type Loot = readonly { item_ref: Ref; drop_rate: number; min_quantity: number; max_quantity: number }[];
const LOOT: Record<Dead, Loot> = {
	bandit: npcdb['barrow-bandit'].loot.entries,
	skeleton: npcdb['barrow-skeleton'].loot.entries,
	'timber-wolf': npcdb['timber-wolf'].loot.entries,
};
/** What a wolf gives whoever skins it. */
export const SKINNED: Ref[] = LOOT['timber-wolf'].map((l) => l.item_ref);

/** Where what is worn shows on a body. */
const SHOWN = ['head', 'chest', 'legs', 'hands', 'feet', 'back'];
/** What someone carrying all this would have on: the first of each thing worn in the same place. */
export const outfit = (...packs: Pack[]): Ref[] => shown(packs.flatMap((p) => p.grid.placed.map(({ item }) => item.item_ref)));

/** Those of some items that show on a body, one in each place. */
export function shown(refs: readonly string[]): Ref[] {
	const on = new Map<string, Ref>();
	for (const ref of refs) {
		const to = kind(ref) && slot(ref);
		if (to && SHOWN.includes(to) && !on.has(to)) on.set(to, ref as Ref);
	}
	return [...on.values()];
}

/** What the player starts in, for now, so that armour is seen and tried from the first step. */
export const STARTER: Ref[] = ['vanguard-helm', 'vanguard-breastplate', 'vanguard-greaves', 'vanguard-gauntlets', 'vanguard-sabatons', 'long-cloak'];

/** Puts the starting armour on, where nothing is worn, unless any of it has been had before. Returns whether it did. */
export function kit(pack: Pack): boolean {
	const worn = Object.values(pack.worn.by_slot).map((i) => i.item_ref);
	if (STARTER.some((ref) => pack.count(ref) || worn.includes(ref))) return false;
	for (const ref of STARTER) pack.worn.by_slot[slot(ref)!] ??= { item_ref: ref, count: 1, wear: 0, tier: 0 };
	return true;
}

/** What someone had on them when they fell: the same each time for the same one, with the archer's arrows and bow. */
export function belongings(kind: Dead, of: string, { arrows = 0, bow = false, worn = 0 } = {}): Pack {
	const id = first(of);
	let seed = 0x9e3779b9;
	for (const c of `${kind} ${id}`) seed = Math.imul(seed ^ c.charCodeAt(0), 0x01000193);
	const roll = dice(seed);
	const pack = new Pack({ grids: { pack: { ...ON, placed: [] } }, worn: { by_slot: {} } });
	const some = (ref: Ref, count: number, print?: number, wear?: number) => count > 0 && pack.add(ref, count, print, wear);
	if (rival(id)) {
		for (const { item_ref, min_quantity: least, max_quantity: most } of npcdb['barrow-necromancer'].loot.entries) some(item_ref, least + roll(most - least + 1));
		some(KEEPS[roll(KEEPS.length)], 1);
		pack.news.length = 0;
		return pack;
	}
	// The order of the rolls, and which are made at all, decide what everyone in a save has.
	if (kind === 'bandit') for (const choice of CLOTHES) some(choice[roll(choice.length)], roll(4) ? 1 : 0);
	for (const { item_ref, drop_rate, min_quantity: least, max_quantity: most } of LOOT[kind]) {
		if (drop_rate < 1 && roll(Math.round(1 / drop_rate))) continue;
		some(item_ref, least + (most > least ? roll(most - least + 1) : 0));
	}
	if (kind === 'bandit') {
		some(GEAR[roll(GEAR.length)], roll(6) ? 0 : 1);
		if (!roll(10)) some(PHOTO, 1, roll(PRINTS.length));
	} else if (kind === 'skeleton') {
		some(OLD[roll(OLD.length)], roll(10) ? 0 : 1);
		if (!roll(7)) some(PHOTO, 1, roll(PRINTS.length));
	}
	some(ARROW, arrows);
	if (bow) some(BOW, 1, undefined, worn);
	pack.news.length = 0;
	return pack;
}
