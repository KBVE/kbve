import type { Asking } from './asked';
import type { Lain } from './felling';
import type { Left } from './beast';
import type { HuntsKept } from './bounty';
import { CELL, type Spot } from './dungeon';
import type { Bed } from './farming';
import type { Game } from './game';
import { placed, sound, type Dweller, type HauntsKept } from './haunts';
import { heading } from './heading';
import { written } from './health';
import { laid as mark } from './layout';
import type { Origin } from './loot';
import type { Pins } from './map';
import { Pack, SWORD, own, type Ref, type Some } from './pack';
import type { ItemsKept } from './rows';
import type { Skill } from './skill';
import { tally, type Dealt, type Drawn } from './tally';
import { beside } from './walker';
import type { Quiver } from './tips';
import type { WalkedKept } from './walked';
import type { Warren, WarrenKept } from './warren';

const marks = new Map<number, string>();
/** The mark of a dungeon's layout, which takes 50 ms or more to work out and stays the same. */
export function laid(seed: number): string {
	const had = marks.get(seed) ?? mark(seed);
	marks.set(seed, had);
	return had;
}

/** Goes up when a save of before can no longer be read. */
const VERSION = 1;
/** How many games can be kept at once. */
export const SLOTS = 3;
/** Where the save before that one is. */
const spare = (slot: number) => `${key(slot)}.before`;

interface Lying {
	ref: Ref;
	print?: number;
	wear?: number;
	sigil?: Ref;
	from?: Origin;
	/** How many, if more than one. */
	count?: number;
	/** For how long it has lain there, in seconds. */
	lain?: number;
	/** What it is called, if the zone may not have it as laid yet. */
	pile?: string;
	/** How high too, out in the valley. */
	at: Spot & { y?: number };
}

/** One of the party's horses: where it stands and faces, where it was left, how it is, and whether it lies dead. */
export interface Kept {
	own: number;
	at: Spot;
	yaw: number;
	post: Spot;
	health: number;
	content: number;
}

/** Where the player was out in the valley, how high, if that was kept, and which way they looked. */
export type Stood = Spot & { y?: number; yaw: number };

/** How high a save has the player. */
export const high = ({ due, feet }: Pick<Game, 'due' | 'feet'>): number | undefined => (due ? due.y : feet.y);

/** The game as it was. */
export interface Save {
	version: number;
	seed: number;
	/** What the player calls whoever they play. */
	name?: string;
	/** When it was made, in milliseconds. */
	when?: number;
	/** Whether the game had only just begun, and starts from the valley again. */
	fresh?: boolean;
	/** How many hours have gone by since the first midnight. */
	hours?: number;
	/** How the dungeon was laid out then, by `laid`. */
	laid?: string;
	at: Spot;
	/** The altar of the dungeon they last prayed at, where a death leads back to. Without one, that is `at`. */
	altar?: Spot;
	yaw: number;
	/** How far the compass is turned there. */
	north?: number;
	health: number;
	energy?: number;
	mana?: number;
	/** The spell that was chosen, by its row. */
	spell?: string;
	/** Those at the number keys, the same. */
	quick?: (string | null)[];
	/** What is on how many of their arrows. */
	tipped?: Quiver;
	kept: ItemsKept;
	/** What the zone was told of as taken from places. */
	drawn?: Drawn;
	/** The page that made it and the last of its deeds that is in it, for who fills the bags from it. */
	told?: [page: number, seq: number];
	/** What they have besides that no room was found for, which is to lie at their feet. */
	over?: Some[];
	/** A trade that was agreed to, and that no sheet has settled. */
	deal?: Dealt;
	/** The tables of the trades that are in it. */
	settled?: number[];
	/** What was asked of the zone's houses and never answered. */
	asked?: Asking[];
	/** The way out that an altar was paid for and has not taken them by yet. */
	leaves?: Paid;
	/** When what is in it was played, if it was only put right or named anew since. */
	played?: number;
	/** The experience had in each profession. */
	skills?: Partial<Record<Skill, number>>;
	/** What was mended of the lifts' machinery, by its floor and what it is, with how long each still runs, in seconds; and what the clerk owes for it. */
	mended?: Record<string, number>;
	owed?: number;
	/** What the player opened, whose pockets are empty and who is wary of them until what hour, and how worn their picks are. */
	thefts?: { opened: string[]; emptied: [string, number][]; wary: [string, number][]; worn: Partial<Record<Ref, number>> };
	/** The bounties taken on, and those paid for. */
	hunts?: HuntsKept;
	warren: WarrenKept;
	haunts: HauntsKept;
	lairs: [hall: string, left: Left][];
	allies: Dweller[];
	/** What lies on the floor to be picked up. */
	drops: Lying[];
	/** What has been taken out of the village's houses, by each house's key in `STEADS`, or by its place in `HAMLET` in an older save. */
	taken?: Record<string, number[]>;
	/** What the player has put down in them, by the same. */
	placed?: Record<string, unknown[]>;
	/** What the map has: the places of the valley that were found, by their ids, what has been seen of the dungeon and of the land, and the player's own pins. */
	chart?: { found: string[]; walked?: WalkedKept; land?: string; pins?: Pins };
	/** The dungeon this game is not in now: the one all share, or the player's own. */
	aside?: Below;
	/** Whether they have just come from that one, with those who go with them. Never kept. */
	comes?: boolean;
	/** What lies out in the valley, and where the player is if they are there. `at` and `yaw` are then where they last came into the dungeon to stay. */
	outside?: { drops: Lying[]; at?: Stood; horses?: Kept[]; /** The wolves of the den who lie dead, by their place among those of every den. */ wolves?: number[]; /** The veins of ore that are worked out, by where they are, and how long each stays so, in seconds. */ veins?: Record<string, number>; /** The same of the loose stones that were taken. */ stones?: Record<string, number>; /** What was picked wild, by where it grew, and how long until each is back, in seconds. */ foraged?: Record<string, number>; /** The plants that were picked, by their spots, and for how many seconds yet each is bare. */ picked?: Record<string, number>; /** The beds of the plot. */ farm?: Bed[]; /** The trees that are felled and the bushes picked over, by where they are, and how long each has yet to grow, in seconds. */ trees?: Record<string, number>; /** Those that lie where they fell and are not all cut up. */ lain?: Record<string, Lain> };
}

/** The deed by which someone paid an altar for the way out. */
export interface Paid {
	page: number;
	seq: number;
	/** Whether they left by themselves, and may still go out by it. */
	owed?: true;
}

/** The dungeon that all who play online are in. */
export const SHARED = 0x6b627665;

/** What of a save is of the dungeon it was made in. */
type Below = Pick<Save, 'seed' | 'laid' | 'at' | 'altar' | 'yaw' | 'north' | 'warren' | 'haunts' | 'lairs' | 'drops'> & { walked?: WalkedKept; pin?: Spot };

const untouched = (): Pick<Below, 'warren' | 'haunts' | 'lairs' | 'drops'> => ({ warren: { blows: [], ajar: [], risen: [], pulled: [], cold: [], hung: [], put: 0 }, haunts: { dead: [], changed: [] }, lairs: [], drops: [] });

/** A save as it goes on in the dungeon all share, or in the player's own. The other is put aside in it as it was. */
export function below(save: Save, shared: boolean, seed: () => number): Save {
	if ((save.seed === SHARED) === shared) return save;
	const { chart = { found: [] } } = save;
	const { walked, pins: { dungeon: pin, ...pins } = {}, ...found } = chart;
	const aside: Below = { seed: save.seed, laid: save.laid, at: save.at, altar: save.altar, yaw: save.yaw, north: save.north, warren: save.warren, haunts: save.haunts, lairs: save.lairs, drops: save.drops, walked, pin };
	// Without a layout it is begun at its start, as one that was laid out anew.
	const { walked: seen, pin: pinned, ...to }: Below = save.aside ?? { seed: shared ? SHARED : seed(), laid: '', at: { x: 0, z: 0 }, yaw: 0, north: undefined, ...untouched() };
	return { ...save, altar: undefined, ...to, aside, comes: true, chart: { ...found, walked: seen, pins: { ...pins, ...(pinned && { dungeon: pinned }) } } };
}

export type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/** A browser may refuse even to be asked. */
export const open = (which: () => Store): Store | null => {
	try {
		return which();
	} catch {
		return null;
	}
};

function taken(store: Store | null, at: string): Save | null {
	try {
		const save = JSON.parse(store?.getItem(at) ?? 'null') as Save | null;
		return save?.version === VERSION ? save : null;
	} catch {
		return null;
	}
}

const OWNER = 'psx.owner';
/** Whose characters are read and written: an account's id, or null for a guest's. It is as it last was until it is known who plays. */
let owner = open(() => localStorage)?.getItem(OWNER) ?? null;
export const owned = (): string | null => owner;
export function belongs(to: string | null, store = open(() => localStorage)): void {
	owner = to;
	try {
		if (to) store?.setItem(OWNER, to);
		else store?.removeItem(OWNER);
	} catch {
		// It is asked again when the page is next loaded.
	}
}
const under = (slot: number, of: string | null) => (of ? `psx.save.${of}.${slot}` : slot ? `psx.save.${slot}` : 'psx.save');
const key = (slot: number) => under(slot, owner);
/** What a guest has in a slot. */
export const guests = (slot: number, store = open(() => localStorage)): Save | null => taken(store, under(slot, null));

/** What is in a slot, or else the one before it, or null if there is nothing that can be read. */
export const read = (slot: number, store = open(() => localStorage)): Save | null => taken(store, key(slot)) ?? taken(store, spare(slot));

/** When what is in a save was played, in milliseconds. */
export const madeAt = ({ played, when }: Pick<Save, 'played' | 'when'>): number => played ?? when ?? 0;

/** Puts the game in its slot, if it has one, in place of what was there. Returns whether it could. */
export function write(save: Save, slot: number | null, store = open(() => localStorage)): boolean {
	if (slot === null) return false;
	try {
		const was = taken(store, key(slot)) && store!.getItem(key(slot));
		store!.setItem(key(slot), JSON.stringify(save));
		// There may be no room for two.
		try {
			if (was) store!.setItem(spare(slot), was);
		} catch {
			store!.removeItem(spare(slot));
		}
		return true;
	} catch {
		return false;
	}
}

/**
 * A save as it can go on in the dungeon there is now. If that has been laid out anew since, what was done to it means nothing, but the
 * player keeps all they carry and whoever goes with them, and begins at its start.
 */
export function fit(was: Save, warren: Warren): { save: Save; moved: boolean } {
	const { at, haunts } = was;
	const save: Save = { ...was, yaw: heading(was.yaw), allies: was.allies.map((who) => sound(who, at)), ...(haunts && { haunts: { ...haunts, changed: haunts.changed.filter(placed).map((who) => sound(who, at)) } }) };
	const now = laid(save.seed);
	if (warren.open(Math.floor(save.at.x / CELL), Math.floor(save.at.z / CELL)) && (save.laid ?? now) === now)
		return { save: save.comes ? { ...save, allies: save.allies.map((who, i) => ({ ...who, at: beside(warren.footing, save.at, save.yaw, i > 0), yaw: save.yaw + Math.PI })) } : save, moved: false };
	const { footing, outlook, start } = warren;
	return {
		moved: !save.comes,
		save: {
			...save,
			at: { ...start },
			altar: undefined,
			yaw: outlook,
			north: undefined,
			...untouched(),
			allies: save.allies.map((who, i) => ({ ...who, at: beside(footing, start, outlook, i > 0), yaw: outlook + Math.PI })),
			chart: { found: save.chart?.found ?? [], land: save.chart?.land, pins: { valley: save.chart?.pins?.valley } },
		},
	};
}


/** The longest name there is, in letters. */
export const LONGEST = 16;
/** A name as it is kept, or nothing where there is none. */
export const named = (text: unknown): string | undefined => (typeof text === 'string' && [...text.replace(/[\s\p{Cc}]+/gu, ' ').trim()].slice(0, LONGEST).join('').trim()) || undefined;

/** Empties a slot, of the save before its last as well. */
export function erase(slot: number, store = open(() => localStorage)): void {
	store?.removeItem(key(slot));
	store?.removeItem(spare(slot));
}

/** The game as it is now. */
export function keep(game: Game): Save {
	const { feet, lairs, life, me, outside, pack, seed, warren } = game;
	const had = new Pack(structuredClone(pack.kept));
	const { kept } = had;
	const over = [...pack.thrown, ...pack.aloft].map((some): Some => ({ ref: some.ref, count: some.count, ...own(some) }));
	if (pack.hand) {
		const { item } = pack.hand;
		const { count, item_ref } = item;
		const { print, sigil, wear } = own(item);
		const left = had.add(item_ref as Ref, count, print, wear, sigil);
		if (left) over.push({ ref: item_ref as Ref, ...own(item), count: left });
	}
	if (pack.offered) over.push(...had.holds(pack.offered.grid.placed.map(({ item }) => item)));
	tally.tidies();
	const { dealt, drawn, settled, told } = tally;
	const save: Save = {
		version: VERSION,
		seed,
		...(game.called && { name: game.called }),
		...(game.aside && { aside: game.aside }),
		when: Date.now(),
		hours: game.hours,
		laid: laid(seed),
		at: outside ? { ...warren.start } : { x: feet.x, z: feet.z },
		altar: { ...warren.start },
		yaw: me.yaw,
		...(!outside && { north: game.north }),
		health: written(life),
		energy: game.energy.now,
		mana: game.mana.now,
		spell: game.spell,
		quick: [...game.quick],
		...(game.tipped.arrows > 0 && { tipped: { ...game.tipped } }),
		kept,
		...(Object.keys(drawn).length && { drawn }),
		...(over.length && { over }),
		...(told && { told }),
		...(dealt && { deal: dealt }),
		...(settled.length && { settled: [...settled] }),
		skills: { ...game.skills.xp },
		warren: warren.keep(),
		haunts: { dead: [], changed: [] },
		lairs: [...lairs],
		allies: [],
		drops: [],
		taken: {},
		placed: {},
		chart: { found: [...game.found], walked: game.walked.kept, land: game.trod.kept, pins: { ...game.pins } },
		outside: { drops: [], ...(outside && { at: { x: feet.x, y: high(game), z: feet.z, yaw: me.yaw } }) },
	};
	// A sword let go of is back in a guest's hand, as it is after a death. The zone was told that an account's lies there.
	for (const [{ dropped }, lie, out] of [[game.lies.dungeon, save.drops, false], [game.lies.valley, save.outside!.drops, true]] as const)
		for (const { item, body, pile } of dropped) {
			const { x, y, z } = body.points[0].at;
			if (!owner && kept.worn && !kept.worn.by_slot[SWORD]) kept.worn.by_slot[SWORD] = item;
			else lie.push({ ref: item.item_ref as Ref, ...own(item), ...(pile && { pile }), at: { x, ...(out && { y }), z } });
		}
	for (const keeps of game.keeps) keeps(save);
	return save;
}
