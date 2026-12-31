import { FILLS, HIVES, KEEPS } from './bees';
import { belongings } from './belongings';
import { boughs, bundles, girth } from './bough';
import { named as placed, pays, type Bounty } from './bounty';
import { JOBS, posted, signed, type Contract } from './contract';
import { gives, teaches } from './craft';
import { GROWS as REGROWN, TWIGS, felling, logs, named as rooted } from './felling';
import { PATCHES, REGROWS, forage, heldBy, type Pick as Herb, type Wild } from './foraging';
import { archer, keeps, quiverful } from './haunts';
import { within } from './lock';
import type { Kind } from './figures';
import { PORTRAIT } from './pack';
import { BARS, PANS, REFILLS } from './panning';
import type { Block, Prop } from './props';
import { itemdb, mapdb, professiondb, questdb } from './rows';
import { SHARED } from './save';
import { action, type Action, type Skill } from './skill';
import { APART, LEVELS, levelOf, within as inLevel } from './stairs';
import { GROWS as BEDDED, known, loose, workOf } from './stone';
import { lesson, type Counts, type Place, type Source } from './tally';
import { KINDS } from './tree';
import { GROVES, REGROWS as ROOTED, ROOTS } from './truffles';
import { VEINS, blows, frees, heart, named, type Vein } from './vein';
import { planted, woods, type Tree } from './valley';
import { Warren } from './warren';
import { WILDS } from './wild';

/** What an action takes from: which, the most one player has of it from the first until it is `back`, in seconds. */
export interface Growth {
	by: string[];
	most: Counts;
	back: number;
}

/**
 * How much of the shared dungeon is baked. Of each of the first `levels` levels, as `levelOf` has them, the blocks no more than `x` to
 * the west or east of its middle, which is block `level * 64`, and no more than `z` to the north or south of row 0, the last ones too.
 */
export const BELOW = { levels: LEVELS, x: 22, z: 22 };
/** How far out trees are baked, as `OUT` in online/ground.ts, past which nobody goes. */
const OUT = 768;
/** How far apart woods are planted so that their bushes, which reach the least far, leave none out. */
const PLANTS = [-576, -192, 192, 576];
/** The longest that a contract or a bounty is paid after it hung there, in days. */
const PAID = 1800;

const isBaked = (bx: number, bz: number): boolean => levelOf(bx) < BELOW.levels && Math.abs(inLevel(bx)) <= BELOW.x && Math.abs(bz) <= BELOW.z;

function sum(...all: (readonly { ref: string; count: number }[])[]): Counts {
	const by: Counts = {};
	for (const { ref, count } of all.flat()) if (ref in itemdb && count > 0) by[ref] = (by[ref] ?? 0) + count;
	return by;
}
/** The most of each in any of them. */
function either(...all: Counts[]): Counts {
	const by: Counts = {};
	for (const one of all) for (const [ref, count] of Object.entries(one)) by[ref] = Math.max(by[ref] ?? 0, count);
	return by;
}

/** The most a prop may give: a painting is taken off its wall whole. */
export const propped = (p: Prop): Counts => (p.kind === 'painting' ? { [PORTRAIT]: 1 } : sum(within(p)));

/** The most one of the dead may have on them. What there is no room for goes by what else they have, so with and without the bow and arrows. */
export function had(kind: Kind, id: string): Counts {
	const bow = archer(id);
	const on = (arrows: number, bow: boolean) => sum(belongings(kind, id, { arrows, bow }).grid.placed.map(({ item }) => ({ ref: item.item_ref, count: item.count })));
	return bow ? either(on(quiverful(id), true), on(0, true), on(quiverful(id), false), on(0, false)) : on(0, false);
}

/** All that a block holds. */
export function holds({ foes, heaps, props }: Pick<Block, 'foes' | 'heaps' | 'props'>, bx: number, bz: number): (Place & { most: Counts })[] {
	return [
		...props.map((p) => ({ kind: 'prop' as const, id: p.id, most: propped(p) })),
		...foes.map((_, i) => `${bx},${bz},${i}`).map((id) => ({ kind: 'foe' as const, id, most: had(keeps(foes[0]), id) })),
		...heaps.filter((h) => h.trap || h.guard).map(({ id }) => ({ kind: 'foe' as const, id, most: had('skeleton', id) })),
	].filter(({ most }) => Object.keys(most).length);
}

let warren: Warren | null = null;
const baked = new Map<string, Map<string, Counts>>();
/** What one of the shared dungeon holds, by its own id, if it is baked. */
function below(kind: 'prop' | 'foe', id: string): Source | null {
	const [, x, z] = /^(-?\d+),(-?\d+),/.exec(id) ?? [];
	const [bx, bz] = [Number(x), Number(z)];
	if (x === undefined || !isBaked(bx, bz)) return null;
	const block = `${bx},${bz}`;
	let all = baked.get(block);
	if (!all) baked.set(block, (all = new Map(holds((warren ??= new Warren(SHARED)).block(bx, bz), bx, bz).map((h) => [`${h.kind} ${h.id}`, h.most]))));
	const most = all.get(`${kind} ${id}`);
	return most ? { kind, id, most } : null;
}

/** A prop or one of the dead that something is taken from, in the dungeon of `seed`, or null where the zone knows of none. */
export const prop = (seed: number, id: string): Source | null => (seed === SHARED ? below('prop', id) : null);
export const foe = (seed: number, id: string): Source | null => (seed === SHARED ? below('foe', id) : null);

const best = (skill: Skill, a: Action) => gives(a, professiondb[skill].max_level, () => 0);
const times = (n: number, all: readonly { ref: string; count: number }[]) => all.map(({ ref, count }) => ({ ref, count: count * n }));
/** What is taken by one action, all at once. */
const once = (skill: Skill, a: Action, back: number): Growth => ({ by: [a.ref], most: sum(best(skill, a)), back });
const [BOUGH, LEAF, BARK] = (['gather-branches', 'gather-leaves', 'strip-bark'] as const).map((ref) => action('woodcutting', ref));

function vein({ ore }: Pick<Vein, 'ore'>): Growth {
	const a = action('mining', ore);
	return { by: [ore], most: sum(times(blows(a), frees(a, professiondb.mining.max_level, () => 0)), heart(a, () => 0), [{ ref: 'stone', count: 1 }]), back: mapdb['ore-seam'].respawn_time_secs };
}
function tree({ kind, size }: Pick<Tree, 'kind' | 'size'>): Growth {
	const of = KINDS[kind];
	if (of.build === 'bush') return { by: [BOUGH.ref, LEAF.ref], most: sum(times(TWIGS, [BOUGH, LEAF].flatMap((a) => best('woodcutting', a)))), back: REGROWN };
	const [a, all] = [felling({ kind }), boughs(of)];
	const left = of.dead ? 0 : 1;
	const most = sum(
		times(logs(a, 1, 0), best('woodcutting', a)),
		times(all.reduce((n, b) => n + bundles(girth(b, size), 0), 0) + left, best('woodcutting', BOUGH)),
		times(left && all.length + 1, best('woodcutting', LEAF)),
		times(left, best('woodcutting', BARK)),
	);
	return { by: [a, ...(left || all.length ? [BOUGH] : []), ...(left ? [LEAF, BARK] : [])].map(({ ref }) => ref), most, back: REGROWN };
}

const VEIN = 'vein ';
const TREE = 'tree ';
const shapes = new Map<Wild, readonly { act: string | null }[]>();
const shape = (kind: Wild) => shapes.get(kind) ?? shapes.set(kind, WILDS[kind]().holds).get(kind)!;
let few: Map<string, Growth> | null = null;
/** All that grows in the valley but for the trees, by its name there. */
const valley = (): ReadonlyMap<string, Growth> =>
	(few ??= new Map([
		...VEINS.map((v): [string, Growth] => [VEIN + named(v), vein(v)]),
		...loose().map((s): [string, Growth] => [`stone ${known(s)}`, once('mining', workOf(s), BEDDED)]),
		...PATCHES.flatMap((p) => p.plants.flatMap(([kind], i) => shape(kind).flatMap(({ act }, k): [string, Growth][] => (act ? [[`pick ${heldBy(p, i, k)}`, once('foraging', forage(act as Herb), REGROWS)]] : [])))),
		...GROVES.map((_, i): [string, Growth] => [`grove ${i}`, once('foraging', ROOTS, ROOTED)]),
		...HIVES.map((_, i): [string, Growth] => [`hive ${i}`, once('farming', KEEPS, FILLS)]),
		...BARS.map((_, i): [string, Growth] => [`bar ${i}`, once('mining', PANS, REFILLS)]),
	]));

const inside = ({ x, z }: { x: number; z: number }): boolean => Math.max(Math.abs(x), Math.abs(z)) < OUT;

function grown(id: string): Growth | null {
	const had = valley().get(id);
	if (had) return had;
	if (id.startsWith(TREE)) {
		const [x, z] = id.slice(TREE.length).split(',').map(Number);
		const t = woods().find((t) => Math.abs(t.x - x) < 0.1 && Math.abs(t.z - z) < 0.1 && TREE + rooted(t) === id);
		return t && inside(t) ? tree(t) : null;
	}
	const [, x, z] = /^vein (-?\d+),(-?\d+),vein \d+$/.exec(id) ?? [];
	if (x === undefined) return null;
	const lode = (warren ??= new Warren(SHARED)).block(Number(x), Number(z)).veins?.find((v) => VEIN + v.id === id);
	return lode ? vein(lode) : null;
}

/** All that grows, by the names the zone has it by. Those of the woods take some seconds. */
export function growths(): Map<string, Growth> {
	const all = new Map(valley());
	for (const x of PLANTS) for (const z of PLANTS) for (const t of planted({ x, z })) if (inside(t)) all.set(TREE + rooted(t), tree(t));
	for (const [bx, bz, { veins }] of blocks()) for (const v of veins ?? []) if (isBaked(bx, bz)) all.set(VEIN + v.id, vein(v));
	return all;
}

/** What a vein in the caves gives by its ore, for the zone to go by past what is baked of them. */
export const lodes = (all: ReadonlyMap<string, Growth>): Record<string, Growth> => Object.fromEntries([...all].flatMap(([id, g]): [string, Growth][] => (/^vein -?\d+,-?\d+,/.test(id) ? [[g.by[0], g]] : [])));

const skillOf = new Map((Object.keys(professiondb) as Skill[]).flatMap((s) => ((professiondb[s] as { actions?: readonly Action[] }).actions ?? []).map((a): [string, [Skill, Action]] => [a.ref, [s, a]])));
/** What grows somewhere in the valley, or in the dungeon that all share, by its name. */
export function growth(id: string): Source | null {
	const of = grown(id);
	if (!of) return null;
	const { back, by, most } = of;
	const much = Object.values(most).reduce((n, m) => n + m, 0);
	const taught: Counts = {};
	for (const [skill, a] of by.map((ref) => skillOf.get(ref)!)) taught[lesson(skill)] = Math.max(taught[lesson(skill)] ?? 0, teaches(a, a.required_level, true) * much);
	return { kind: 'growth', id, most: { ...most, ...taught }, back };
}
/** Works out now what the first thing taken would else stop the game for. */
export function ready(seed: number): void {
	valley();
	prop(seed, '0,0,0');
}
export const veined = (v: Vein & { id?: string }, seed: number): Source | null => (v.id === undefined ? growth(VEIN + named(v)) : seed === SHARED ? growth(VEIN + v.id) : null);
export const wooded = (t: Pick<Tree, 'x' | 'z'>): Source | null => growth(TREE + rooted(t));

const due = (day: number, today: number): boolean => day <= today && today - day <= PAID;
/** What a hunting contract pays, handed in on a day. */
export function job({ ref, day }: Pick<Contract, 'ref' | 'day'>, today: number): Source | null {
	const { currency, xp, xp_skill_ref } = questdb[ref].rewards;
	return due(day, today) && posted(day).includes(ref) ? { kind: 'contract', id: signed(ref, day), most: { coin: currency, [lesson(xp_skill_ref)]: xp } } : null;
}
/** What one named on the board pays, brought in on a day. */
export function bounty(b: Pick<Bounty, 'seed' | 'day' | 'slot'>, today: number): Source | null {
	const { coin, xp } = pays()[b.slot];
	return b.seed === SHARED && due(b.day, today) ? { kind: 'bounty', id: placed(b), most: { coin, [lesson('shadowcraft')]: xp } } : null;
}

/** What a save or a deed calls by its kind and id, in the dungeon of `seed`. */
export function sourced({ kind, id }: Place, seed: number): Source | null {
	if (kind === 'prop') return prop(seed, id);
	if (kind === 'foe') return foe(seed, id);
	return kind === 'growth' && (seed === SHARED || !/,vein /.test(id)) ? growth(id) : null;
}

export const contracts = (): Record<string, { coin: number; xp: Counts }> =>
	Object.fromEntries(JOBS.map((ref) => [ref, { coin: questdb[ref].rewards.currency, xp: { [questdb[ref].rewards.xp_skill_ref]: questdb[ref].rewards.xp } }]));
export const bounties = (): { coin: number; xp: Counts }[] => pays().map(({ coin, xp }) => ({ coin, xp: { shadowcraft: xp } }));

/** Every block that is baked, laid out as a page has it. */
export function* blocks(warren = new Warren(SHARED)): Generator<[bx: number, bz: number, made: Block]> {
	for (let level = 0; level < BELOW.levels; level++)
		for (let bx = level * APART - BELOW.x; bx <= level * APART + BELOW.x; bx++) for (let bz = -BELOW.z; bz <= BELOW.z; bz++) yield [bx, bz, warren.block(bx, bz)];
}

/** What each prop and foe of the dungeon that all share holds, for the zone: apps/chuckrpg/game/zone/src/sources.bin, as zone/src/sources.rs reads it. */
export function packed(): Uint8Array {
	const utf8 = new TextEncoder();
	const items = Object.keys(itemdb);
	const at = new Map(items.map((ref, i) => [ref, i]));
	const all = [...blocks()].flatMap(([bx, bz, made]) => holds(made, bx, bz)).map(({ kind, id, most }) => ({ kind: kind === 'prop' ? 1 : 2, id, most: Object.entries(most) }));
	// Every id is ASCII, whose order in UTF-16 is that of its bytes.
	all.sort((a, b) => a.kind - b.kind || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
	const out: number[] = [...utf8.encode('PSR1')];
	const u16 = (n: number) => out.push(n & 255, n >> 8);
	const text = (s: string) => {
		const bytes = utf8.encode(s);
		out.push(bytes.length, ...bytes);
	};
	u16(items.length);
	items.forEach(text);
	u16(all.length & 0xffff);
	u16(all.length >>> 16);
	for (const { kind, id, most } of all) {
		out.push(kind);
		text(id);
		out.push(most.length);
		for (const [ref, count] of most) {
			u16(at.get(ref)!);
			u16(count);
		}
	}
	return Uint8Array.from(out);
}
