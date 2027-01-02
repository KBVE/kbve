/** What an account's character has as the zone holds it, and what is done to that here, told to it deed by deed. */
import { ALTAR, Due, FEE } from './altar';
import { BAGS, laidOut, stows, within } from './bags';
import type { Ask, Placed } from './ledger';
import { STAYS } from './loot';
import { ARROW, BOW, BROKEN, Pack, TORCH, heldOf, isItem, kind, own, sigilOf, type Ref, type Some } from './pack';
import { broke, draws, joined, like as told, looks, met, named as isNamed, partOf, parts, piled, sorts, swapped as turned, type Part } from './piles';
import type { HeldItem, ItemsKept } from './rows';
import type { Skill, Skills } from './skill';
import type { Stray } from './strays';
import { opened } from './smithing';
import { words } from './words';

/** One pile as the zone has it. */
export interface Told {
	item: string;
	count: number;
	wear?: number;
	print?: number;
	sigil?: string;
}
/** As zone/src/sheet.rs keeps it. */
export interface Sheet {
	have: Record<string, number>;
	/** What each of `BAGS` has; none until the zone has filled them. */
	bags?: Record<string, Record<string, number>>;
	skills: Record<string, number>;
	vitals?: { health: number; energy: number; mana: number } | null;
	/** What was taken off the ground since the save it goes with, where that is not plain. */
	taken?: Told[];
	/** The trades that were struck since the save it goes with, the oldest first. */
	deals?: { table: number; gave: Told[]; got: Told[] }[];
	/** What lies for them alone, by the page that laid it and its number there; none until the zone has named those of the save. */
	piles?: { page: number; number: number; items: Told[] }[];
	place?: { foot: [x: number, y: number, z: number]; yaw: number; below: boolean } | null;
	/** The last deed of each page that was weighed. */
	pages?: [page: number, ack: number][];
}
/** By the numbers of `ZoneDeedKind`. */
export const DEEDS = { found: 1, used: 2, bought: 3, sold: 4, made: 5, laid: 6, moved: 7 } as const;
export type DeedKind = keyof typeof DEEDS;
/** By the numbers of `ZoneSourceKind`. */
export const SOURCES = { prop: 1, foe: 2, growth: 3, contract: 4, bounty: 5 } as const;
/** What something is taken from, as deeds and saves name it. */
export interface Place {
	kind: keyof typeof SOURCES;
	id: string;
}
/** One entry of a heap on the ground: by the heap's id, or where that is empty by the page and deed that laid it. */
export interface Lies {
	kind: 'lying';
	id: string;
	page: number;
	seq: number;
	number: number;
}
/** What is laid on the ground together: each entry is numbered by its place in `items`, from 1. */
export interface Laying {
	at: [x: number, y: number, z: number];
	below: boolean;
	items: Some[];
}
/** Where a deed has things go from or to, when that is not the player: also one of `BAGS`, a house, where one thing is taken or put, or the ground. */
export type Where = Place | Lies | { kind: 'bag'; id: string } | { kind: 'shelf'; id: string; take: number } | { kind: 'shelf'; id: string; put: Pick<Placed, 'into' | 'slot'> };
/** How many there are of each thing, and of each `lesson`. */
export type Counts = Record<string, number>;
export interface Source extends Place {
	/** The most it gives. */
	most: Counts;
	/** How long after the first of it there is as much again, in seconds, if that is the player's own. */
	back?: number;
}
/** What experience in a skill is counted by, which no item is called. */
export const lesson = (skill: string): string => `+${skill}`;
export interface Deed {
	page: number;
	seq: number;
	kind: DeedKind;
	by: string;
	changes: [ref: string, by: number][];
	learnt: [skill: string, xp: number][];
	/** What it was taken from, if it was moved, or whose it was that they used up. */
	from?: Where;
	/** Where it was moved to. */
	to?: Where;
	/** What it lays on the ground. */
	heap?: Laying;
	/** What the thing it takes off the ground is like. */
	like?: Omit<Some, 'ref' | 'count'>;
	/** Whether what was asked of a house has come to the player. */
	given?: true;
	/** What of it went on which pile, what of it came off one, and what of them is no more. */
	lain?: Part[];
	again?: Part[];
	gone?: Part[];
	/** What those it takes from one of the dead are like, which only a page knows. */
	came?: Part[];
	/** Whether it finds or lays what never was with the player, but fell where nobody had count of it: the one goes right before the other. */
	fell?: true;
	filed?: 1 | 2;
}
/** How much was told of as taken from places, by kind and id: of each player's own, since when the zone knew of the first, in milliseconds, and how long until there is as much again, in seconds. */
export type Drawn = Record<string, { had: Counts; back?: number; since?: number }>;
/** What the zone answers. */
export interface Own {
	page: number;
	ack: number;
	refused: number[];
	sheet?: Sheet;
	kept: number;
	kept_ms: number;
}
type Xp = Partial<Record<Skill, number>>;

/** This page's number, which no other has. */
export const PAGE = crypto.getRandomValues(new Uint32Array(1))[0] || 1;

/** How long there is between two counts, in seconds. */
const EVERY = 0.25;
/** How much worth and experience one unsent deed may gather: the zone refuses a deed whole. */
const FULL = 200;
/** How many unsent deeds back one may be put in with another. */
const BACK = 8;

/** How many things may lie about under a name, well within the 384 that a sheet has, and how many of them one deed has. */
const ROOM = 300;
const PARTS = 64;
/** How many places are kept count of, past which the first go. */
const PLACES = 800;
/** How much later than the zone a place is taken to give again, in milliseconds. */
const LATE = 30_000;

const named = (at: Where): string => (at.kind === 'lying' ? `lying ${at.id || `${at.page}.${at.seq}`} ${at.number}` : `${at.kind} ${at.id}`);
const worth = (ref: string): number => Math.max(1, kind(ref)?.sell_price ?? Math.floor((kind(ref)?.buy_price ?? 0) / 2));
const weight = ({ changes, learnt }: Deed): number => changes.reduce((n, [ref, by]) => n + worth(ref) * by, 0) + learnt.reduce((n, [, xp]) => n + xp, 0);
/** Whether two go from the same to the same, and so could be one. A house gives each thing by itself. */
const alike = (a: Deed, b: Deed): boolean =>
	a.kind === b.kind && a.by === b.by && [a, b].every(({ from, to }) => from?.kind !== 'shelf' && to?.kind !== 'shelf') && (['from', 'to'] as const).every((end) => (a[end] && named(a[end])) === (b[end] && named(b[end])));
const costs = ({ changes }: Deed, ref: string): number => changes.reduce((n, [what, by]) => n + (what === ref ? Math.max(0, -by) : 0), 0);
const gone = ({ kind }: Deed): boolean => kind === 'used' || kind === 'laid';

/** Whether something used up is what something found was packed in. */
const holds = (used: Deed['changes'], found: Deed['changes']): boolean => used.some(([ref]) => found.some(([of]) => of === opened(ref)?.ref));

function sums(to: [string, number][], from: readonly [string, number][]): void {
	for (const [key, by] of from) {
		const one = to.find(([k]) => k === key);
		if (one) one[1] += by;
		else to.push([key, by]);
	}
}

const count = (all: readonly Some[] | undefined, ref: string): number => (all ?? []).reduce((n, some) => n + (some.ref === ref ? some.count : 0), 0);
const thing = ([, ref, count, look]: Part): Some => ({ ref: ref as Ref, count, ...look });
/** How many of each thing some parts are. */
function changed(all: readonly Part[]): Deed['changes'] {
	const by: Deed['changes'] = [];
	for (const [, ref, n] of all) if (n) sums(by, [[ref, n]]);
	return by;
}

/** How many there are of each thing the player has, wherever they have it. */
export function totals(pack: Pack, into = new Map<string, number>()): Map<string, number> {
	into.clear();
	const put = (ref: string, count: number) => into.set(ref, (into.get(ref) ?? 0) + count);
	for (const { item } of pack.grid.placed) put(item.item_ref, item.count);
	for (const on in pack.worn.by_slot) put(pack.worn.by_slot[on].item_ref, pack.worn.by_slot[on].count);
	if (pack.hand) put(pack.hand.item.item_ref, pack.hand.item.count);
	for (const { ref, count } of [...pack.thrown, ...pack.aloft]) put(ref, count);
	for (const { item } of pack.offered?.grid.placed ?? []) put(item.item_ref, item.count);
	return into;
}

/** What changes hands between two players, each pile as it is. */
export interface Deal {
	gave: readonly Some[];
	got: readonly Some[];
}
/** One that was agreed to at a table of that number, as a save has it until a sheet has settled it. */
export interface Dealt extends Deal {
	table: number;
	/** Whom it is with. */
	name?: string;
	/** Whether the zone has said that it is done. */
	done?: true;
}
/** What a save has of trades: the one agreed to that no sheet has settled, and the tables of those settled in it. */
export interface Dealings {
	deal?: Dealt | null;
	settled?: readonly number[];
	/** The page that made the save and the last of its deeds in it. */
	told?: readonly [page: number, seq: number];
}
/** How many tables a save has of those that were settled: more than the 32 that the zone ever tells of, so none of them is taken for new. */
const TABLES = 64;
/** Whether two are the same but for how many. */
const same = (a: Some, b: Some): boolean => a.ref === b.ref && (a.print ?? 0) === (b.print ?? 0) && Math.round(a.wear ?? 0) === Math.round(b.wear ?? 0) && (a.sigil ?? '') === (b.sigil ?? '');

/** Takes so many away for good: what lies loose before what is offered and that before what is worn, the worse before the better. Only what is `like` one, if that is given, and first of what is offered. Returns what that was. */
export function loses(pack: Pack, ref: string, count: number, like?: Some): Some[] {
	const lost: Some[] = [];
	const from = (one: { count: number }, of: Omit<Some, 'ref' | 'count'>) => {
		if (like && !same({ ref: ref as Ref, count: 1, ...of }, like)) return false;
		const n = Math.min(count, one.count);
		one.count -= n;
		count -= n;
		if (n) lost.push({ ref: ref as Ref, ...of, count: n });
		return !one.count;
	};
	const worse = (a: HeldItem, b: HeldItem) => Number(!!sigilOf(a)) - Number(!!sigilOf(b)) || b.wear - a.wear || a.count - b.count;
	const lies = (of: Pack | null) => {
		for (const laid of of?.grid.placed.filter(({ item }) => item.item_ref === ref).sort((a, b) => worse(a.item, b.item)) ?? []) if (from(laid.item, own(laid.item))) of!.scrap(laid);
	};
	if (like) lies(pack.offered);
	lies(pack);
	if (pack.hand?.item.item_ref === ref && from(pack.hand.item, own(pack.hand.item))) pack.hand = null;
	for (const all of [pack.thrown, pack.aloft]) for (const some of all.filter((t) => t.ref === ref)) if (from(some, own(some))) all.splice(all.indexOf(some), 1);
	lies(pack.offered);
	const { by_slot } = pack.worn;
	for (const [on, item] of Object.entries(by_slot).filter(([, i]) => i.item_ref === ref).sort(([, a], [, b]) => worse(a, b))) if (count && from(item, own(item))) delete by_slot[on];
	pack.refit(true);
	return lost;
}

/** Has each change of a deed made where it is: with the player, who has no name, or in a bag. */
function makes({ kind, changes, from, to, given }: Deed, does: (bag: string, ref: string, by: number) => void): void {
	const [out, into] = [from, to].map((w) => (w?.kind === 'bag' ? w.id : null));
	for (const [ref, by] of changes) {
		if (kind !== 'moved') {
			does(out ?? '', ref, by);
			continue;
		}
		if (out !== null || !from) does(out ?? '', ref, -by);
		// The zone may yet say no to what is asked of a house.
		if (into !== null || (!to && (from?.kind !== 'shelf' || given))) does(into ?? '', ref, by);
	}
}

/** All a pack has of a thing, wherever it is. */
const every = (pack: Pack, ref: string): Some[] =>
	[...[...(pack.offered?.grid.placed ?? []), ...pack.grid.placed, ...(pack.hand ? [pack.hand] : [])].map(({ item }) => item), ...Object.values(pack.worn.by_slot)]
		.map((item): Some => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }))
		.concat(pack.thrown, pack.aloft)
		.filter((some) => some.ref === ref);
/** Whether two of a kind are the same but for how worn they are. */
const akin = (a: Some, b: Some): boolean => (a.sigil ?? '') === (b.sigil ?? '') && (a.print ?? 0) === (b.print ?? 0);
/** How unlike two of a kind are: by the sigil before the print, and that before the wear. */
const unlike = (a: Some, b: Some): number => Number((a.sigil ?? '') !== (b.sigil ?? '')) * 1e6 + Number((a.print ?? 0) !== (b.print ?? 0)) * 1e5 + Math.abs((a.wear ?? 0) - (b.wear ?? 0));
const many = (all: readonly Some[]): number => all.reduce((n, { count }) => n + count, 0);

/** So many of a stray that another has now: it becomes what the player has too many of, as it was one like that they let go. */
interface Swap {
	stray: Stray;
	count: number;
}
/** What of trades is settled. `comes` is what comes in first where the sheet has more: what was got, and then what went only for being near. */
interface Settled {
	settled: number[];
	comes: Some[];
	/** What of what was got was not given on. */
	got: Some[];
	swaps: Swap[];
	/** Whether anything was taken away. */
	went: boolean;
}

/**
 * Settles the trades of a sheet that are not settled yet. What was given goes, from whoever has it and wherever it lies, or else the nearest to it.
 * `known` is what else may have come in and gone again, and `strays` what no sheet has count of.
 */
function settles(pack: Pack, sheet: Sheet, { deal, settled = [] }: Dealings, known: Some[], strays: () => Stray[]): Settled {
	const tells = new Set((sheet.deals ?? []).map(({ table }) => table));
	const tolds = (sheet.deals ?? []).map(({ table, gave, got }): Dealt => ({ table, gave: gave.map(told), got: got.map(told) }));
	if (deal?.done && !tells.has(deal.table)) tolds.push(deal);
	const all = [...settled];
	const got: Some[] = [];
	const near: Some[] = [];
	const swaps: Swap[] = [];
	let went = false;
	const lying = once(() => strays().filter(({ from }) => !from));
	const packs = (ref: Ref): Pack[] => BAGS.flatMap((name, i) => {
		if (!within(pack.kept, i).get(ref)) return [];
		const { carried, worn } = laidOut(pack.kept, name);
		return [carried, ...worn.map((w) => w.pack)];
	});
	for (const one of tolds) {
		if (all.includes(one.table)) continue;
		all.push(one.table);
		// Only what was agreed to in this very save was surely in it.
		const mine = deal?.table === one.table;
		for (const some of one.gave) {
			let left = some.count;
			const from = (of: Pack, what: Some): Some[] => {
				const lost = loses(of, some.ref, Math.min(left, what.count), what);
				left -= many(lost);
				went ||= lost.length > 0;
				return lost;
			};
			const lies = (is: (s: Some) => boolean) => lying().filter(({ some: s }) => s.ref === some.ref && s.count && is(s));
			const swap = (stray: Stray) => {
				const count = Math.min(left, stray.some.count);
				stray.some = { ...stray.some, count: stray.some.count - count };
				left -= count;
				swaps.push({ stray, count });
			};
			const strewn = () => {
				if (left) for (const stray of lies((s) => same(s, some))) if (left) swap(stray);
			};
			for (const of of [pack, ...packs(some.ref)]) if (left) from(of, { ...some, count: left });
			if (mine) strewn();
			for (const had of [...got, ...known].filter((s) => same(s, some))) {
				const n = Math.min(left, had.count);
				had.count -= n;
				left -= n;
			}
			if (!mine && !same(some, { ref: some.ref, count: 1 })) strewn();
			while (left > 0) {
				// It may have been worn on since.
				const [next] = [
					...every(pack, some.ref).map((s) => ({ s, takes: () => from(pack, s) })),
					...packs(some.ref).flatMap((of) => every(of, some.ref).filter((s) => akin(s, some)).map((s) => ({ s, takes: () => from(of, s) }))),
					...(mine ? lies((s) => akin(s, some) && (s.wear ?? 0) >= (some.wear ?? 0)).map((stray) => ({ s: stray.some, takes: () => (swap(stray), []) })) : []),
				].sort((a, b) => unlike(a.s, some) - unlike(b.s, some));
				if (!next) break;
				const lost = next.takes();
				if (!mine || !akin(next.s, some)) near.push(...lost);
			}
		}
		got.push(...one.got.map((some) => ({ ...some })));
	}
	// None that is still told of is forgotten, however old.
	const old = new Set(all.filter((table) => !tells.has(table)).slice(0, Math.max(0, all.length - TABLES)));
	return { settled: all.filter((table) => !old.has(table)), comes: [...got, ...near], got, swaps, went };
}

/** Has each stray that is another's be one of `spare`, or nothing where none is left. */
function swapped(swaps: readonly Swap[], spare: readonly Some[]): void {
	for (const { stray, count } of swaps) {
		const { some } = stray;
		const is = spare.find((s) => s.ref === some.ref && s.count);
		const n = Math.min(count, is?.count ?? 0);
		if (is) is.count -= n;
		// A pile of more than one is of what is all alike.
		stray.some = { ...(some.count ? some : { ref: some.ref, ...(is && own(is)) }), count: some.count + n };
	}
	for (const stray of new Set(swaps.map((s) => s.stray))) stray.be(stray.some.count ? stray.some : null);
}

/** Has it made only the first time it is asked for. */
function once<T>(makes: () => T): () => T {
	let made: { of: T } | null = null;
	return () => (made ??= { of: makes() }).of;
}

/** Takes so much of a pile from where it lies, and nothing that only is of its kind. An arrow may have broken since. */
function lifts(strays: readonly Stray[], [pile, ref, count, look]: Part): Some[] {
	const some: Some = { ref: ref as Ref, count, ...look };
	return taken(strays.filter((s) => s.pile === pile && (s.some.ref === ref ? same(s.some, some) : broke(s.some.ref, ref))), count);
}
function taken(strays: readonly Stray[], count: number): Some[] {
	const all: Some[] = [];
	for (const stray of strays) {
		const { some } = stray;
		const n = Math.min(count, some.count);
		if (!n) continue;
		count -= n;
		all.push({ ...some, count: n });
		stray.some = { ...some, count: some.count - n };
		stray.be(stray.some.count ? stray.some : null);
	}
	return all;
}
/** How many of each thing the player, who has no name, and each bag have by the sheet and what is still owed to it. */
function reckoned(sheet: Sheet, owes: readonly Deed[]): Map<string, Map<string, number>> {
	const have = new Map([['', new Map(Object.entries(sheet.have))]]);
	for (const name of BAGS) if (sheet.bags?.[name]) have.set(name, new Map(Object.entries(sheet.bags[name])));
	for (const deed of owes) {
		const { changes, from, kind, to } = deed;
		// The zone will not have more go into a bag than there is after a trade.
		const of = kind === 'moved' && to?.kind === 'bag' && (!from || from.kind === 'bag') && have.get(from?.id ?? '');
		if (of && changes.some(([ref, by]) => (of.get(ref) ?? 0) < by)) continue;
		makes(deed, (bag, ref, by) => have.get(bag)?.set(ref, (have.get(bag)!.get(ref) ?? 0) + by));
	}
	return have;
}

/** Takes away what is on a pile by the sheet and lies nowhere yet, as far as the sheet has fewer or something else `came` for it, off a pile or in a trade: the very same before one that was worn on since, and out of what has too many before the rest. Returns whether anything went. */
function yields(pack: Pack, sheet: Sheet, owes: readonly Deed[], lacks: readonly { some: Some }[], came: readonly Some[]): boolean {
	const left = lacks.map(({ some }) => ({ ...some }));
	for (const some of left)
		for (const is of came.filter((s) => same(s, some))) {
			const n = Math.min(some.count, is.count);
			[some.count, is.count] = [some.count - n, is.count - n];
		}
	if (!many(left)) return false;
	const all = [...reckoned(sheet, owes)].map(([name, wants]) => {
		const bag = name ? laidOut(pack.kept, name) : null;
		const now = () => (bag ? within(pack.kept, BAGS.indexOf(name)) : totals(pack));
		return { packs: bag ? [bag.carried, ...bag.worn.map((w) => w.pack)] : [pack], over: (ref: string) => (now().get(ref) ?? 0) - Math.max(0, wants.get(ref) ?? 0) };
	});
	let went = false;
	for (const is of [same, akin])
		for (const some of left)
			for (const { packs } of [...all].sort((a, b) => b.over(some.ref) - a.over(some.ref)))
				for (const one of packs)
					for (const like of every(one, some.ref).filter((s) => is(s, some)).sort((a, b) => unlike(a, some) - unlike(b, some))) {
						const n = Math.min(some.count, like.count, all.reduce((sum, { over }) => sum + over(some.ref), many(came.filter((s) => s.ref === some.ref))));
						if (n <= 0) continue;
						some.count -= many(loses(one, some.ref, n, like));
						went = true;
					}
	return went;
}

/** What a bag had no room for. */
type Left = Some & { bag: string };

/** Puts a pack, the bags and skills right by the sheet and what is still owed to it. What the pack has no room for is thrown down. `known` is what things may be like that it lacks, and before all else what `comes`; `piles` lifts what of a thing may never have been laid, and what was `refused` goes before all else. Returns whether anything was wrong, what is left over of the bags, and what went or could have come and nobody has. */
function rights(pack: Pack, xp: Xp, sheet: Sheet, owes: readonly Deed[], known: readonly Some[] = [], comes: readonly Some[] = [], piles: (ref: string, count: number) => Some[] = () => [], refused: readonly Some[] = []): { wrong: boolean; left: Left[]; spare: Some[] } {
	const have = reckoned(sheet, owes);
	const knows = new Map(Object.entries(sheet.skills));
	for (const { learnt } of owes) for (const [skill, by] of learnt) knows.set(skill, (knows.get(skill) ?? 0) + by);
	let wrong = false;
	const left: Left[] = [];
	const lost: Some[] = [];
	const first = comes.map((s) => ({ ...s }));
	const may = [...owes.flatMap(({ changes, like }) => (like ? changes.map(([ref, count]) => ({ ref: ref as Ref, ...like, count })) : [])), ...known.map((s) => ({ ...s }))];
	const all = [...have].map(([name, wants]) => {
		const bag = name ? laidOut(pack.kept, name) : null;
		return { name, bag, wants, now: bag ? within(pack.kept, BAGS.indexOf(name)) : totals(pack) };
	});
	for (const { bag, wants, now } of all)
		for (const [ref, count] of now) {
			let over = count - Math.max(0, wants.get(ref) ?? 0);
			if (over <= 0) continue;
			for (const no of bag ? [] : refused.filter((s) => s.ref === ref)) {
				const some = loses(pack, ref, Math.min(over, no.count), no);
				over -= many(some);
				lost.push(...some);
			}
			for (const one of bag ? [bag.carried, ...bag.worn.map((w) => w.pack)] : [pack]) {
				const some = loses(one, ref, over);
				over -= some.reduce((n, s) => n + s.count, 0);
				lost.push(...some);
			}
			wrong = true;
		}
	const told = pack.news.length;
	for (const { name, bag, wants, now } of all)
		for (const [ref, count] of wants) {
			let short = count - (now.get(ref) ?? 0);
			// A newer page may have had what this one has no row of.
			if (short <= 0 || !isItem(ref)) continue;
			wrong = true;
			const has = (s: Some) => s.ref === ref && s.count > 0;
			const up = name ? [] : piles(ref, short - many([...first, ...lost].filter(has)));
			while (short > 0) {
				// What was taken off one place is what another is short of.
				const was = [...first, ...lost, ...up.filter((s) => s.sigil || s.print !== undefined || s.wear), ...may, ...up].find(has);
				const some = { ref: ref as Ref, ...was, count: Math.min(short, was?.count ?? short) };
				if (was) was.count -= some.count;
				short -= some.count;
				const over = { ...some, count: bag ? stows(bag, name, some) : pack.add(some.ref, some.count, some.print, some.wear, some.sigil) };
				if (!over.count) continue;
				if (bag) left.push({ ...over, bag: name });
				else pack.thrown.push(over);
			}
		}
	pack.news.length = told;
	for (const skill of new Set([...Object.keys(xp), ...knows.keys()]) as Set<Skill>) {
		const much = knows.get(skill) ?? 0;
		if (Math.floor(xp[skill] ?? 0) === much) continue;
		xp[skill] = much;
		wrong = true;
	}
	return { wrong, left, spare: [...lost, ...first] };
}

/** What a sheet tells of things taken off the ground. */
const picked = ({ taken = [] }: Sheet): Some[] => taken.map(told);
/** What they lay on the ground, which the sheet has the player still have if the zone refused it. */
const heaped = (owes: readonly Deed[]): Some[] => owes.flatMap(({ heap }) => heap?.items ?? []);
/** The same of what `laid` laid for them alone and is no more. */
const lapsed = (owes: readonly Pick<Deed, 'gone' | 'lain'>[], laid = owes): Some[] => owes.flatMap(({ gone = [] }) => gone.filter((off) => laid.some(({ lain }) => lain?.some((on) => on[0] === off[0] && same(thing(on), thing(off))))).map(thing));

function frees(strays: readonly Stray[], pile: string): Stray[] {
	const all = strays.filter((s) => s.pile === pile);
	for (const stray of all) {
		stray.frees();
		delete stray.pile;
	}
	return all;
}
/** What fell and was refused lies there without a name. Returns that: whether it was found is only to be told by how many the sheet has. */
function unnames(weighed: readonly Deed[], { piles }: Sheet, strays: () => readonly Stray[]): Stray[] {
	const off = (pile: string) => !piles!.some(({ page, number }) => `${page}.${number}` === pile) && !weighed.some(({ again = [] }) => again.some(([of]) => of === pile));
	return weighed.flatMap(({ fell, lain = [] }) => (fell && piles ? lain.flatMap(([pile]) => (off(pile) ? frees(strays(), pile) : [])) : []));
}
/** A dead archer's bow and arrows lie in a save without a name. Lifts as many of them, and of those `freed`, as the player may have come by since, but for those that `went` from a pile. */
const plunder = (strays: () => readonly Stray[], went: readonly Some[], freed: readonly Stray[]) => (ref: string, count: number): Some[] => {
	const theirs = [...freed, ...(ref === ARROW || ref === BOW ? strays().filter((s) => s.loose) : [])].filter((s) => s.some.ref === ref);
	return taken(theirs, Math.max(0, count - many(went.filter((s) => s.ref === ref))));
};

/** Those the sheet does not have in it yet. */
const uncovered = (owes: readonly Deed[], { pages = [] }: Sheet): Deed[] => owes.filter(({ page, seq }) => !pages.some(([p, ack]) => p === page && seq <= ack));

/** Why the pack changes, and what was in it before. */
interface Reason {
	kind: DeedKind;
	by: string;
	from?: Source;
	pile?: string;
	fell?: true;
	was?: Map<string, Some>;
}

export class Tally {
	private line: ((deed: Deed) => void) | null = null;
	private pack: Pack | null = null;
	private skills: Skills | null = null;
	private owed: Deed[] = [];
	/** Those that have never been sent, which can still be added to. */
	private readonly loose = new Set<Deed>();
	/** The last deed of each page that the zone has in its sheet, as told on this line. */
	private readonly acks = new Map<number, number>();
	/** The last thing moved on this line, which waits a moment for more from the same place. */
	private open: Deed | null = null;
	private written: number | null = null;
	private last = 0;
	/** What the player has, and then what each of `BAGS` does. */
	private had = [null, ...BAGS].map(() => new Map<string, number>());
	private now = [null, ...BAGS].map(() => new Map<string, number>());
	/** Who waits to hear what the zone says to what was asked of its houses, by the deed. */
	private readonly asks = new Map<number, (made: boolean) => void>();
	private readonly knew: Record<string, number> = {};
	private readonly within: Reason[] = [];
	private piles = 0;
	/** What is on each pile as far as is known here, from when it is first asked for. */
	private known: Map<string, Some[]> | null = null;
	/** What was lifted from where the zone would not have it laid, until a sheet has it in the pack. */
	private back: Some[] = [];
	/** What laid a thing that fell and was refused, until a sheet tells by how many it has whether the player found it. */
	private fallen: Deed[] = [];
	private taken = new Map<string, Drawn[string]>();
	private since = 0;
	/** Whether no sheet was heard yet: the first may tell of what an earlier page took. */
	private early = true;
	/** What the deeds laid that are no longer owed, until the first sheet of a line: whether they were refused may never have been heard. */
	private lain: Some[] | null = [];
	/** Whether something was refused that somebody else had first, and no sheet has come since. */
	private late = false;
	/** What the player agreed to give another for what, until it is off or a sheet has settled it. */
	private deal: Dealt | null = null;
	/** Whether the line that was agreed on is there: no sheet has it before the zone says that it is done. */
	private waits = false;
	/** The tables of the trades that are in the pack. */
	private tables: readonly number[] = [];
	filed: 0 | 1 | 2 = 0;
	private dates: number[] = [];
	private dropped = false;
	/** What the zone would not have laid on the ground, which is laid where it knows of no place until there is another line. */
	readonly shy = new Set<string>();
	/** What an altar was paid for the way out. */
	readonly due = new Due();
	/** Told of each answer, before the pack is put right by it. Returns whether something on the ground was refused that lies there still. */
	heard: (page: number, ack: number, refused: readonly number[]) => boolean = () => false;
	/** What the zone has as gone from one of the dead, while there is a line. */
	gone: (foe: string) => ReadonlyMap<string, number> | undefined = () => undefined;
	/** What lies where nobody counts it, for a trade to be settled by. */
	strays: () => Stray[] = () => [];
	/** Lays at the player's feet what is on a pile and lies nowhere. */
	relays: (all: readonly { pile: string; some: Some }[]) => void = () => {};

	/** Sends a deed; null while there is no line. Those before it have been sent, or are owed. */
	get tells(): ((deed: Deed) => void) | null {
		return this.line;
	}
	set tells(line: ((deed: Deed) => void) | null) {
		this.line = line;
		if (!line) this.waits = false;
		// What was heard but is not on the disk may be heard anew, and what grows is counted from then.
		for (const { from } of this.owed) if (from?.kind === 'growth') delete this.taken.get(named(from))?.since;
		if (!line && this.open) this.loose.add(this.open);
		this.open = null;
		if (!line) return;
		this.due.line();
		this.loose.clear();
		this.shy.clear();
		this.lain = [];
		this.dates = [];
		// A zone that was stopped may have lost some: it tells anew which it has.
		this.acks.clear();
	}

	/** Whether it keeps count of anyone, who is the zone's then. */
	get counts(): boolean {
		return this.pack !== null;
	}

	/** When all that is done was on the zone's disk, in milliseconds, or null while any of it is not. */
	get kept(): number | null {
		return this.owed.length ? null : this.written;
	}

	/** This page and the last of its deeds, which with those before is all that was done; null for whoever is not the zone's. */
	get told(): [page: number, seq: number] | null {
		this.settles();
		return this.pack && [PAGE, this.last];
	}

	/** What was taken from places, to be kept with the character. */
	get drawn(): Drawn {
		return structuredClone(Object.fromEntries(this.taken));
	}

	/** Begins to keep count of a character's pack and skills. `owes` is what an earlier page had no answer to, `drawn` what those before took, and `dealings` what the save has of trades. */
	opens({ pack, skills }: { pack: Pack; skills: Skills }, owes: readonly Deed[] = [], drawn: Drawn = {}, { deal = null, settled = [] }: Dealings = {}): void {
		this.known = null;
		[this.pack, this.skills] = [pack, skills];
		this.taken = new Map(Object.entries(structuredClone(drawn)));
		this.owed = structuredClone([...owes]);
		this.recalls();
		this.loose.clear();
		this.acks.clear();
		this.asks.clear();
		[this.back, this.fallen] = [[], []];
		this.last = this.owed.reduce((n, d) => (d.page === PAGE ? Math.max(n, d.seq) : n), this.last);
		this.written = null;
		this.since = 0;
		this.early = true;
		this.lain = [];
		this.late = false;
		[this.filed, this.dates, this.dropped] = [0, [], false];
		[this.deal, this.waits, this.tables] = [structuredClone(deal), false, [...settled]];
		for (const name of BAGS) laidOut(pack.kept, name);
		if (this.asides()) pack.news.push(words('barter.aside', { name: deal?.name ?? '?' }));
		this.counted();
		// What a load has lie there may run out before anything asks for it.
		void this.mine;
	}

	/** Has what the player agreed to give be aside, wherever they have it by now: nobody can lay, sell or use it until a sheet tells how that ended. Returns whether there is any. */
	asides(): boolean {
		const { deal, pack } = this;
		if (!deal || !pack) return false;
		const items = deal.gave.flatMap((some) => loses(pack, some.ref, some.count, some)).map(heldOf);
		pack.regains();
		if (!items.length) return false;
		pack.offered = new Pack({ grids: { pack: { width: 10, height: 50, placed: [] } }, worn: { by_slot: {} } });
		pack.thrown.push(...pack.offered.holds(items));
		return true;
	}

	/** What a pile is called that is laid where the zone knows of no place. There is room for one more by then. */
	calls(): string {
		this.clears();
		return `${PAGE}.${++this.piles}`;
	}

	/** Has something that fell of no place the zone knows be a pile, so that it is had once. Returns what that is called. */
	falls(all: readonly Some[]): string | undefined {
		if (!this.pack || !all.length) return undefined;
		const { aloft } = this.pack;
		const some = all.map((s) => ({ ...s }));
		// Named first, as that may tell of a pile that gives way, and the find goes right before the laying.
		const pile = this.calls();
		this.deed('found', '', () => void aloft.push(...some), undefined, undefined, true);
		this.deed('laid', '', () => some.forEach((s) => aloft.splice(aloft.indexOf(s), 1)), undefined, pile, true);
		return pile;
	}

	/** Splits what one has into what the player laid there, as that pile, and what is not theirs. */
	parted(pile: string | undefined, all: readonly Some[]): (Some & { pile?: string })[] {
		const bare = all.map((some): Some => ({ ref: some.ref, count: some.count, ...own(some) }));
		if (!this.pack || !isNamed(pile)) return bare;
		const left = this.borne(this.strays().filter(({ worn }) => !worn)).get(pile) ?? [];
		return bare.flatMap((some) => {
			const n = draws(left, some, some.count, true);
			return [...(n ? [{ ...some, count: n, pile }] : []), ...(n < some.count ? [{ ...some, count: some.count - n }] : [])];
		});
	}

	private get mine(): Map<string, Some[]> {
		if (this.known) return this.known;
		this.known = new Map();
		for (const { pile, some, worn } of this.strays()) if (isNamed(pile) && !worn) this.puts(pile, some);
		return this.known;
	}

	private puts(pile: string, some: Some): void {
		this.mine.set(pile, [...(this.mine.get(pile) ?? []), { ...some }]);
	}

	/** Takes up to so many off a pile, the very same first or `only` those, and returns how many there were. */
	private backs(pile: string | undefined, some: Some, only = false): number {
		const has = isNamed(pile) && this.mine.get(pile);
		if (!has) return 0;
		const very = draws(has, some, some.count, true);
		const n = only ? very : very + draws(has, some, some.count - very, false);
		const left = has.filter(({ count }) => count);
		if (left.length) this.mine.set(pile, left);
		else this.mine.delete(pile);
		return n;
	}

	/** Has the least worth of what lies there go first, where there is no room for one more. */
	private clears(): void {
		if (!this.pack) return;
		this.settles();
		const lies = this.strays().filter(({ pile }) => isNamed(pile));
		if (lies.length < ROOM) return;
		const cheap = ({ ref, count }: Some) => (ref === ARROW || ref === BROKEN || ref === TORCH ? 0 : STAYS.has(ref) ? Infinity : worth(ref) * count);
		const over = lies.filter((s) => !s.worn).sort((a, b) => cheap(a.some) - cheap(b.some)).slice(0, lies.length - ROOM + 1);
		if (!over.length) return;
		void this.mine;
		this.ends(over.map(({ pile, some }) => partOf(pile!, some, this.backs(pile, some))).filter(([, , n]) => n));
		for (const stray of over) stray.be(null);
		this.pack.news.push(words('news.too_much_lies'));
	}

	/** Tells what is no more of what the player laid, though nobody took it. */
	tidies(): void {
		if (!this.pack) return;
		this.settles();
		this.ends(this.missing.map((part) => partOf(part[0], thing(part), this.backs(part[0], thing(part)))));
	}

	private ends(all: readonly Part[]): void {
		const gone = all.map((part) => partOf(part[0], thing(part), part[2] - this.unfells(part))).filter(([, , n]) => n);
		const tells = (some: Part[]) => this.did('used', '', [], [], undefined, undefined, undefined, { gone: some });
		// The zone refuses a deed whole, so what it may not have goes by itself.
		const unsure = new Set(this.owed.flatMap(({ lain = [] }) => lain.map(([pile]) => pile)));
		const sure = gone.filter((part) => !this.early && !unsure.has(part[0]));
		for (const part of gone) if (!sure.includes(part)) tells([part]);
		for (let i = 0; i < sure.length; i += PARTS) tells(sure.slice(i, i + PARTS));
	}

	/** Has as much of what fell and was never told of not have fallen: were its find refused, it would be laid out of what the player has. Returns how much. */
	private unfells([pile, ref, count, look]: Part): number {
		const at = this.owed.findIndex((d) => d.fell && this.loose.has(d) && d.lain?.some(([of]) => of === pile));
		const [found, laid] = [this.owed[at - 1], this.owed[at]];
		if (!laid || !this.loose.has(found)) return 0;
		const lain = laid.lain!.map(([, of, n, is]) => ({ ref: of as Ref, count: n, ...is }));
		const n = draws(lain, { ref: ref as Ref, count, ...look }, count, true);
		laid.lain = lain.filter((s) => s.count).map((s) => partOf(pile, s, s.count));
		const was = laid.changes;
		laid.changes = changed(laid.lain).map(([of, by]) => [of, -by]);
		// What was taken up of it since is found still.
		sums(found.changes, was);
		sums(found.changes, laid.changes.map(([of, by]) => [of, -by]));
		found.changes = found.changes.filter(([, by]) => by);
		for (const deed of [laid, found].filter(({ changes }) => !changes.length)) {
			this.owed.splice(this.owed.indexOf(deed), 1);
			this.loose.delete(deed);
		}
		return n;
	}

	private acked({ page, seq }: Deed): boolean {
		return seq <= (this.acks.get(page) ?? 0);
	}

	/** Has at least what is still owed be taken, which a save from just before does not know of. */
	private recalls(): void {
		const all = new Map<string, Counts>();
		for (const { kind, from, changes, learnt } of this.owed) {
			if (kind !== 'moved' || !from || !(from.kind in SOURCES)) continue;
			const key = named(from);
			const had = all.get(key) ?? {};
			all.set(key, had);
			for (const [what, n] of [...changes, ...learnt.map(([skill, xp]): [string, number] => [lesson(skill), xp])]) had[what] = (had[what] ?? 0) + n;
		}
		for (const [key, owed] of all) {
			const { had = {}, back } = this.taken.get(key) ?? {};
			for (const what in owed) had[what] = Math.max(had[what] ?? 0, owed[what]);
			this.taken.set(key, { had, ...(back && { back }) });
		}
	}

	/** Does something to the pack that has a reason the zone is to know, with a `pile` that lies about for the player alone if it is one. Uncounted it is only done. */
	deed<T>(kind: DeedKind, by: string, does: () => T, from?: Source, pile?: string, fell?: true): T {
		const on = this.within.at(-1);
		if (!this.pack || (on?.kind === kind && on.by === by && on.from?.kind === from?.kind && on.from?.id === from?.id && on.pile === pile)) return does();
		this.settles();
		if (isNamed(pile)) void this.mine;
		this.within.push({ kind, by, from, pile, fell, ...((isNamed(pile) || from?.kind === 'foe') && { was: looks(this.pack) }) });
		try {
			return does();
		} finally {
			this.settles();
			this.within.pop();
			if (on?.was) on.was = looks(this.pack);
		}
	}

	/** What a block of the dungeon holds, or one of the dead has, is as it was laid out. */
	renews(kind: 'prop' | 'foe', id: string): void {
		const name = named({ kind, id });
		for (const key of this.taken.keys()) if (key === name || (kind === 'prop' && key.startsWith(`${name},`))) this.taken.delete(key);
	}

	/** The zone has told all there is of the dungeon: what it does not say is `hurt` is as it was laid out. Props take nothing back, so the zone's count is enough for them. */
	anew(hurt: ReadonlySet<string>): void {
		for (const key of this.taken.keys())
			if (key.startsWith('prop ') || (key.startsWith('foe ') && !hurt.has(key.slice(4)))) this.taken.delete(key);
			else this.fades(key);
	}

	/** Has no more be remembered of one of the dead than the zone has as gone and this page still owes: the rest was before they were laid out anew. */
	private fades(key: string): void {
		const had = this.taken.get(key)?.had;
		const gone = key.startsWith('foe ') ? this.gone(key.slice(4)) : undefined;
		if (!had || !gone) return;
		const owed = this.owed.filter(({ from, kind, page }) => page === PAGE && kind === 'moved' && from && named(from) === key).flatMap(({ changes }) => changes);
		for (const what in had) had[what] = Math.min(had[what], owed.reduce((n, [ref, by]) => n + (ref === what ? by : 0), gone.get(what) ?? 0));
	}

	/** What the player agreed to and no sheet has settled, to be kept with the character. */
	get dealt(): Dealt | null {
		return structuredClone(this.deal);
	}

	/** The tables of the trades that are settled, to be kept with them. */
	get settled(): readonly number[] {
		return this.tables;
	}

	/** The player agrees to a deal, or it is `done`, or off without one: once it is done or the line is gone the next sheet settles it. No deed tells of it. */
	trades(deal: Dealt | null): void {
		// One of an earlier line is only settled by a sheet.
		if (this.pack && (deal || this.waits)) [this.deal, this.waits] = [deal, !!deal && !deal.done];
	}

	/** Tells at once of all that was done. */
	hurries(): void {
		this.settles();
		this.sends();
	}

	/** Finds what has changed since; once a frame. */
	tick(dt: number): void {
		this.since += dt;
		if (this.since < EVERY) return;
		this.since = 0;
		this.settles();
		this.sends();
	}

	/** All that is not on the zone's disk yet, the oldest first, but for what it refused: sent again on each new line, and kept with the save. */
	owes(): Deed[] {
		this.settles();
		return structuredClone(this.owed);
	}

	/** Pays an altar for the way out, if there is nothing to wait for and the zone to say so. Returns whether it did. */
	leaves(): boolean {
		const { due, line, pack } = this;
		if (!pack || !line || due.paid || !this.deed('used', ALTAR, () => pack.pay(FEE))) return false;
		due.pays(PAGE, this.last);
		return true;
	}

	/** Returns whether the pack was put right, and with it what is worn. */
	hears(own: Own): boolean {
		const wrong = this.weighed(own);
		this.due.hears(own, ({ page, seq }) => this.owed.some((d) => d.page === page && d.seq === seq));
		return wrong;
	}

	drops(page: number, seq: number): void {
		this.weighed({ page, ack: seq, refused: [], kept: seq, kept_ms: 0 });
		this.dropped = true;
	}

	private weighed({ page, ack, refused, kept, kept_ms, sheet }: Own): boolean {
		if (kept_ms) this.written = kept_ms;
		if (this.dates.length ? this.dates.at(-1) !== kept_ms : sheet) this.dates.push(kept_ms);
		if (page === PAGE && kept > 0) this.filed = 2;
		else if (this.dates.length > 2) this.filed ||= 1;
		if (!this.pack || !this.skills) return false;
		this.settles();
		if (page === PAGE) this.answers(ack, refused);
		const heard = this.acks.get(page) ?? 0;
		this.acks.set(page, ack);
		const unheard = new Set(this.owed.flatMap(({ page, seq, from }) => (from?.kind === 'growth' && seq > (this.acks.get(page) ?? 0) ? [named(from)] : [])));
		for (const { from } of this.owed.filter((d) => d.page === page && d.seq > heard && d.seq <= ack)) {
			const one = from?.kind === 'growth' && !unheard.has(named(from)) && this.taken.get(named(from));
			if (one) one.since = Date.now();
		}
		const lies = this.heard(page, ack, refused);
		this.late ||= this.owed.some((d) => d.page === page && refused.includes(d.seq) && ['prop', 'foe', 'shelf', ...(lies ? [] : ['lying'])].includes(d.from?.kind ?? ''));
		const no = this.owed.filter((d) => d.page === page && refused.includes(d.seq));
		for (const deed of no) {
			const { fell, kind, lain = [], seq } = deed;
			const unfound = no.some((d) => d.fell && d.kind === 'found' && d.seq === seq - 1);
			if (fell && kind === 'laid') this.fallen.push(deed);
			if (!fell) this.back.push(...this.lapses([deed]));
			for (const part of lain) {
				const [pile, ref, , look] = part;
				const n = this.backs(pile, thing(part), true);
				if (!fell) this.back.push(...lifts(this.strays(), [pile, ref, n, look]));
				else if (unfound) frees(this.strays(), pile);
			}
			// What fell and was not to be found would else be laid out of what they have of it.
			const after = fell && kind === 'found' && this.owed.find((d) => d.fell && d.lain && d.page === page && d.seq === seq + 1 && !refused.includes(d.seq));
			if (after) this.keeps(after.lain!);
			this.unlays(deed, refused);
		}
		const back = no.filter(({ heap }) => heap);
		for (const deed of back) this.returns(deed);
		if (back.length) this.counted();
		const done = (d: Deed) => d.page === page && (d.seq <= kept || refused.includes(d.seq));
		const over = this.owed.filter((d) => done(d) && !back.includes(d));
		this.lain?.push(...heaped(over), ...this.lapses(over));
		this.owed = this.owed.filter((d) => !done(d));
		if (!sheet) {
			if (back.length) this.pack.news.push(words('news.put_right'));
			return back.length > 0;
		}
		const due = uncovered(this.owed, { ...sheet, pages: [...(sheet.pages ?? []), ...this.acks] });
		const strays = once(this.strays);
		const freed = unnames([...this.fallen.splice(0), ...this.owed.filter((d) => !due.includes(d))], sheet, strays);
		const { owes, piles } = piled(sheet, due) ?? { owes: due, piles: null };
		if (piles) void this.mine;
		const ran = this.lapses(this.owed);
		const [worn, loose] = [true, false].map((is) => (piles ? strays() : []).filter((s) => !!s.worn === is));
		const on = piles ? this.borne(loose) : new Map<string, Some[]>();
		const { went, lacks, turned } = piles ? sorts(loose, piles) : { went: [], lacks: [], turned: [] };
		went.push(...this.stays(worn, on, lacks));
		// What was surely refused goes before what may have been.
		const lifted = this.back.splice(0).map((s) => ({ ...s }));
		// What the zone has on the ground may be in the pack already, but may also have come and gone in a trade that is news.
		const known = [...lifted, ...[...(this.early ? picked(sheet) : []), ...(this.lain ?? []), ...heaped(this.owed), ...ran].map((s) => ({ ...s }))];
		const came = went.map((s) => ({ ...s }));
		known.push(...came);
		const { settled, comes, got, swaps } = settles(this.pack, sheet, { deal: this.deal, settled: this.tables }, known, () => unbacked(strays(), piles));
		const traded = settled.some((table) => !this.tables.includes(table));
		this.tables = settled;
		if (!this.waits || (this.deal && settled.includes(this.deal.table))) [this.deal, this.waits] = [null, false];
		const lain = piles ? this.learns(lacks, piles) : [];
		const laid = yields(this.pack, sheet, owes, [...lain, ...turned], [...got, ...came]);
		// Refused once and laid again since, it lies there and is not what they lack.
		for (const { some } of [...lain, ...turned]) draws(lifted, some, some.count, true);
		const { wrong: off, left, spare } = rights(this.pack, this.skills.xp, sheet, owes, known, comes, plunder(this.early ? strays : () => [], went, freed), no.flatMap(({ came = [] }) => came.map(thing)));
		swapped(swaps, spare);
		const wrong = off || laid || back.length > 0;
		const { dropped, late } = this;
		[this.dropped, this.early, this.lain, this.late] = [false, false, null, false];
		this.counted();
		// The zone has it in the bag still: that it goes from there to the player's feet is told as it is found to lie there.
		for (const { bag, ref, count, ...of } of left) {
			const theirs = this.had[BAGS.indexOf(bag) + 1];
			theirs.set(ref, (theirs.get(ref) ?? 0) + count);
			this.pack.thrown.push({ ref, count, ...of });
		}
		if (lain.length) this.relays(lain);
		if (traded) this.pack.news.push(words('barter.done'));
		else if (wrong) this.pack.news.push(words(dropped ? 'news.dropped' : late ? 'news.late' : 'news.put_right'));
		return wrong || traded;
	}

	/** What of all that these laid for them alone is no more, whether that was told or not. */
	private lapses(laid: readonly Deed[]): Some[] {
		if (!laid.some(({ lain }) => lain)) return [];
		return lapsed([...this.owed, { gone: this.missing }], laid);
	}

	/** What was on a pile and is neither there nor on a body, which nobody was told of. */
	private get missing(): Part[] {
		return [...this.borne(this.strays())].flatMap(([pile, all]) => all.filter(({ count }) => count).map((some) => partOf(pile, some, some.count)));
	}

	/** Has what was laid be the player's again, and lie there without a name. */
	private keeps(lain: readonly Part[]): void {
		// Some of it may have been taken up since.
		const again = this.offs(structuredClone([...lain]), true);
		for (const [pile] of lain) frees(this.strays(), pile);
		if (again.length) this.did('found', '', changed(again), [], undefined, undefined, undefined, { again });
	}

	/** Takes up again what a refused deed had taken off the dead and the player laid down since, or one of their own would go for it. */
	private unlays({ came = [], page, seq }: Deed, refused: readonly number[]): void {
		for (const one of came.map(thing)) {
			let left = one.count - many(every(this.pack!, one.ref).filter((s) => same(s, one)));
			for (const { lain = [] } of this.owed.filter((d) => d.page === page && d.seq > seq && !refused.includes(d.seq)))
				for (const part of lain) {
					const [pile, , count, look] = part;
					const n = left > 0 && same(thing(part), one) ? this.backs(pile, { ...one, count: Math.min(left, count) }, true) : 0;
					if (!n) continue;
					const off: Part = look ? [pile, one.ref, n, look] : [pile, one.ref, n];
					lifts(this.strays(), off);
					this.did('found', '', [[one.ref, n]], [], undefined, undefined, undefined, { again: [off] });
					left -= n;
				}
		}
	}

	/** What of the player's is on the dead: all of a pile that does not lie about. */
	private borne(loose: readonly Stray[]): Map<string, Some[]> {
		const on = structuredClone(this.mine);
		const lies = loose.map(({ pile, some }) => ({ of: on.get(pile ?? '') ?? [], some, left: some.count }));
		for (const very of [true, false]) for (const one of lies) one.left -= draws(one.of, one.some, one.left, very);
		return on;
	}

	/** Has the dead keep what a sheet still `lacks`, and takes the rest `on` them off. Returns that. */
	private stays(worn: readonly Stray[], on: ReadonlyMap<string, Some[]>, lacks: readonly { pile: string; some: Some }[]): Some[] {
		for (const { pile, some } of lacks) some.count -= draws(on.get(pile) ?? [], some, some.count, true);
		return [...on].flatMap(([pile, all]) =>
			all.flatMap((some) => {
				const off = some.count ? lifts(worn, [pile, some.ref, some.count, some]) : [];
				this.backs(pile, { ...some, count: many(off) }, true);
				return off;
			}),
		);
	}

	/** Goes by the piles of a sheet from here on. Returns what is there and was not known to be. */
	private learns(lacks: readonly { pile: string; some: Some }[], piles: ReadonlyMap<string, readonly Some[]>): { pile: string; some: Some }[] {
		const was = this.mine;
		this.known = new Map();
		for (const [pile, all] of piles) for (const some of all) if (some.count) this.puts(pile, some);
		const news = new Map<string, number>();
		return lacks.flatMap(({ pile, some }) => {
			const key = `${pile} ${some.ref}`;
			const left = news.get(key) ?? Math.max(0, count(this.known!.get(pile), some.ref) - count(was.get(pile), some.ref));
			const n = Math.min(left, some.count);
			news.set(key, left - n);
			return n ? [{ pile, some: { ...some, count: n } }] : [];
		});
	}

	/** Asks for a thing of a house, or to put one down there, which leaves the pack at once. What is taken comes in with the zone's yes. Returns whether there was one to put. */
	shelves(change: Ask, ref: Ref, done: (made: boolean) => void): boolean {
		if (!this.pack) return false;
		this.settles();
		const puts = 'put' in change;
		if (puts && !this.pack.take(ref)) return false;
		this.counted();
		const at: Where = { kind: 'shelf', id: change.house, ...(puts ? { put: { into: change.put.into, slot: change.put.slot } } : { take: change.take }) };
		this.did('moved', '', [[ref, 1]], [], puts ? undefined : at, puts ? at : undefined);
		this.asks.set(this.last, done);
		return true;
	}

	/** Those that take off the ground and have no answer yet. */
	get takes(): Deed[] {
		return this.owed.filter(({ page, seq, from }) => from?.kind === 'lying' && seq > (this.acks.get(page) ?? 0));
	}

	/** Lays what is aloft in a heap. Returns the deed's number. */
	heaps(all: readonly Some[], at: Laying['at'], below: boolean): number {
		this.settles();
		const { aloft } = this.pack!;
		for (const some of all) aloft.splice(aloft.indexOf(some), 1);
		this.counted();
		const changes: Deed['changes'] = [];
		sums(changes, all.map(({ ref, count }) => [ref, -count]));
		this.did('laid', '', changes, [], undefined, undefined, { at, below, items: all.map((some) => ({ ref: some.ref, count: some.count, ...own(some) })) });
		return this.last;
	}

	/** Takes up to all of an entry off the ground, as many as `does` says it had room for in the pack or in `bag`. Returns the deed's number, or null if that was none. */
	lifts(from: Lies, of: Some, does: () => number, bag?: string): number | null {
		this.settles();
		const count = does();
		this.counted();
		if (!count) return null;
		this.did('moved', '', [[of.ref, count]], [], from, bag === undefined ? undefined : { kind: 'bag', id: bag });
		const deed = this.owed.at(-1)!;
		deed.like = own(of);
		return deed.seq;
	}

	/** Gives back what the zone would not have laid, but for what was taken from it again, which it will refuse as well. */
	private returns({ page, seq, heap, from }: Deed): void {
		const rests = this.owed.filter((d) => d.from?.kind === 'lying' && !d.from.id && d.from.page === page && d.from.seq === seq);
		const { news } = this.pack!;
		const told = news.length;
		if (!from)
			heap!.items.forEach(({ ref, count, print, wear, sigil }, i) => {
				if (!isItem(ref)) return;
				this.shy.add(ref);
				const again = rests.filter((d) => (d.from as Lies).number === i + 1).reduce((n, d) => n + d.changes[0][1], 0);
				const left = count - again && this.pack!.add(ref, count - again, print, wear, sigil);
				if (left) this.pack!.thrown.push({ ref, count: left, print, wear, sigil });
			});
		news.length = told;
		this.owed = this.owed.filter((d) => !rests.includes(d));
	}

	/** Gives what the zone has said yes to, and gives back what it would not have put down. */
	private answers(ack: number, refused: readonly number[]): void {
		for (const deed of this.owed) {
			const done = deed.page === PAGE && this.asks.get(deed.seq);
			const no = refused.includes(deed.seq);
			if (!done || (!no && deed.seq > ack)) continue;
			this.asks.delete(deed.seq);
			const [ref] = deed.changes[0];
			if (!no) deed.given = true;
			if (!deed.to !== no && this.pack!.add(ref as Ref, 1)) this.pack!.thrown.push({ ref: ref as Ref, count: 1 });
			this.counted();
			done(!no);
		}
	}

	private counting(into: Map<string, number>[]): Map<string, number>[] {
		return into.map((of, i) => (i ? within(this.pack!.kept, i - 1, of) : totals(this.pack!, of)));
	}

	private counted(): void {
		this.counting(this.had);
		for (const skill in this.knew) delete this.knew[skill];
		const { xp } = this.skills!;
		for (const skill in xp) this.knew[skill] = Math.floor(xp[skill as Skill]!);
	}

	/** Tells what has changed since it was last looked at, for the reason there is now. */
	private settles(): void {
		if (!this.pack) return;
		const now = this.counting(this.now);
		const { had, knew } = this;
		const more: Deed['changes'] = [];
		const less: Deed['changes'] = [];
		const learnt: Deed['learnt'] = [];
		const all = new Map<string, number[]>();
		const differs = (ref: string, i: number, by: number) => {
			if (!by) return;
			if (!all.has(ref)) all.set(ref, now.map(() => 0));
			all.get(ref)![i] = by;
		};
		now.forEach((of, i) => {
			for (const [ref, count] of of) differs(ref, i, count - (had[i].get(ref) ?? 0));
			for (const [ref, count] of had[i]) if (!of.has(ref)) differs(ref, i, -count);
		});
		[this.had, this.now] = [now, had];
		const { xp } = this.skills!;
		for (const skill in xp) {
			const much = Math.floor(xp[skill as Skill]!);
			if (much > (knew[skill] ?? 0)) learnt.push([skill, much - (knew[skill] ?? 0)]);
			knew[skill] = much;
		}
		const on: Reason = this.within.at(-1) ?? { kind: 'used', by: '' };
		const [before, after] = [on.was, on.was && looks(this.pack)];
		on.was = after;
		const other = before && after && isNamed(on.pile) ? turned(before, after) : [];
		if (!all.size && !learnt.length && !other.length) return;
		const [first, last]: [ref: string, from: number, to: number, count: number][][] = [[], []];
		const eaten: [ref: string, from: number, count: number][] = [];
		for (const [ref, by] of all) {
			for (const [from] of by.entries())
				for (const [to] of by.entries()) {
					const n = Math.min(-by[from], by[to]);
					if (n <= 0) continue;
					(from ? first : last).push([ref, from, to, n]);
					by[from] += n;
					by[to] -= n;
				}
			// What a bag has come by, or lost other than to be used up, goes by way of the player.
			for (let i = 1; i < by.length; i++) {
				if (by[i] < 0 && on.kind === 'used') {
					eaten.push([ref, i, by[i]]);
					continue;
				}
				if (by[i] > 0) last.push([ref, 0, i, by[i]]);
				else if (by[i]) first.push([ref, i, 0, -by[i]]);
				by[0] += by[i];
			}
			if (by[0]) (by[0] > 0 ? more : less).push([ref, by[0]]);
		}
		for (const [ref, n] of other) (sums(more, [[ref, n]]), sums(less, [[ref, -n]]));
		const of = (changes: Deed['changes']) => changes.flatMap((change): Part[] => (before && after ? parts(on.pile ?? '', change, before, after) : [['', change[0], Math.abs(change[1])]]));
		const bag = (i: number): Where | undefined => (i ? { kind: 'bag', id: BAGS[i - 1] } : undefined);
		const gone = (moves: typeof first) => moves.sort((a, b) => a[1] - b[1] || a[2] - b[2]).forEach(([ref, from, to, n]) => this.did('moved', '', [[ref, n]], [], bag(from), bag(to)));
		gone(first);
		for (const [ref, from, n] of eaten) this.did('used', '', [[ref, n]], [], bag(from));
		this.because(on, of(more), less, of(less), learnt);
		gone(last);
	}

	/** Tells what the player came by and is rid of, for a reason: `came` and `went` are what that was like. */
	private because(on: Reason, came: Part[], less: Deed['changes'], went: Part[], learnt: Deed['learnt']): void {
		if (!came.length && !less.length && !learnt.length) return;
		const { kind, by, from } = on;
		const more = changed(came);
		if (kind === 'bought' || kind === 'sold' || kind === 'made') return this.did(kind, by, [...less, ...more], learnt);
		// What is of the pile comes off it before the place gives any, or it would be there again.
		const off = this.offs(came, true);
		if (from) return this.moves(from, on, off, came, less, went, learnt);
		const found = () => this.finds(on, off, came, learnt);
		// Only what is opened goes before what was in it.
		const packed = holds(less, more);
		if (!packed) found();
		if (less.length) this.did(kind === 'laid' ? 'laid' : 'used', kind === 'used' ? by : '', less, [], undefined, undefined, undefined, kind === 'laid' ? this.piling(on, went) : {});
		if (packed) found();
	}

	/** Takes what is off a pile out of what came. Returns that. */
	private offs(came: Part[], only: boolean): Part[] {
		return came.flatMap((part): Part[] => {
			const [pile, ref, , look] = part;
			const n = this.backs(pile, thing(part), only);
			part[2] -= n;
			return n ? [look ? [pile, ref, n, look] : [pile, ref, n]] : [];
		});
	}

	/** Tells what was found: what came off a pile by itself, or a pile that is refused would take the rest with it. */
	private finds(on: Reason, off: Part[], came: Part[], learnt: Deed['learnt']): void {
		// Off a body, where things are laid and taken alike, what is not the very same is the dead one's own.
		const again = joined(off, this.offs(came, on.kind === 'laid'));
		const rest = changed(came);
		if (again.length) this.did('found', '', changed(again), [], undefined, undefined, undefined, { again });
		if (rest.length || learnt.length) this.did('found', '', rest, learnt, undefined, undefined, undefined, on.fell && { fell: on.fell });
	}

	/** What goes on a pile, which has it from here on. */
	private piling({ fell, pile }: Reason, went: Part[]): Pick<Deed, 'lain' | 'fell'> {
		if (!isNamed(pile)) return {};
		for (const part of went) this.puts(pile, thing(part));
		return { lain: went, ...(fell && { fell }) };
	}

	/** Tells what came of a place as moved from there, as far as it has as much, and the rest as found. The dead and what else is laid open take things back. */
	private moves(from: Source, on: Reason, off: Part[], came: Part[], less: Deed['changes'], went: Part[], learnt: Deed['learnt']): void {
		const { by } = on;
		const key = named(from);
		this.fades(key);
		const was = this.taken.get(key);
		const had = was && !(from.back && was.since && Date.now() > was.since + from.back * 1000 + LATE) ? was.had : {};
		const gives = (what: string, count: number): number => {
			const n = Math.max(0, Math.min(count, (from.most[what] ?? 0) - (had[what] ?? 0)));
			if (n) had[what] = (had[what] ?? 0) + n;
			return n;
		};
		// The zone reckons when there is as much again from when it hears, so what is taken twice before it does is found.
		const [moved, taught, knew]: [string, number][][] = [[], [], []];
		const like: Part[] = [];
		for (const part of came) {
			const n = gives(part[1], part[2]);
			if (n) sums(moved, [[part[1], n]]);
			if (n && on.was) joined(like, [[part[0], part[1], n, ...(part[3] ? [part[3]] : [])] as Part]);
			part[2] -= n;
		}
		for (const [skill, xp] of learnt) {
			const n = gives(lesson(skill), xp);
			if (n) taught.push([skill, n]);
			if (n < xp) knew.push([skill, xp - n]);
		}
		if (moved.length || taught.length) {
			this.taken.delete(key);
			// The zone has not heard of this one, so when there is as much again is not known until it has.
			this.taken.set(key, { had, ...(from.back && { back: from.back }) });
			for (const first of this.taken.keys()) if (this.taken.size > PLACES) this.taken.delete(first);
			this.did('moved', by, moved, taught, { kind: from.kind, id: from.id }, undefined, undefined, like.length ? { came: like } : {});
		}
		this.finds(on, off, came, knew);
		if (less.length) this.did(from.kind === 'foe' ? 'laid' : 'used', '', less, [], undefined, undefined, undefined, from.kind === 'foe' ? this.piling(on, went) : {});
	}

	private did(kind: DeedKind, by: string, changes: Deed['changes'], learnt: Deed['learnt'], from?: Where, to?: Where, heap?: Laying, of: Pick<Deed, 'lain' | 'again' | 'gone' | 'came' | 'fell'> = {}): void {
		const deed: Deed = { page: PAGE, seq: 0, kind, by, changes, learnt, ...(from && { from }), ...(to && { to }), ...(heap && { heap }), ...of };
		if (this.joins(deed)) return;
		this.sends();
		deed.seq = ++this.last;
		this.owed.push(deed);
		if (!this.line) this.loose.add(deed);
		else if (kind === 'moved' && from?.kind !== 'shelf' && to?.kind !== 'shelf') this.open = deed;
		else this.line(structuredClone(deed));
	}

	private sends(): void {
		if (this.open) this.line?.(structuredClone(this.open));
		this.open = null;
	}

	/**
	 * Puts a deed in with one like it that was never sent. What was found may as well have been found earlier, and what was used or laid
	 * may go before the same of other things, but neither goes before what may have brought it. Returns whether nothing is left of it.
	 */
	private joins(deed: Deed): boolean {
		if (deed.heap || deed.gone || deed.fell) return false;
		if (deed.kind === 'moved' || deed.from) return this.follows(deed);
		if (deed.by || this.line) return false;
		for (let i = this.owed.length - 1; i >= Math.max(0, this.owed.length - BACK); i--) {
			const was = this.owed[i];
			if (!this.loose.has(was) || was.kind === 'moved' || was.from || was.heap || was.gone) return false;
			if (was.kind === deed.kind && mixes(was, deed) && (gone(deed) || weight(was) + weight(deed) <= FULL)) {
				sums(was.changes, deed.changes);
				sums(was.learnt, deed.learnt);
				for (const of of ['lain', 'again'] as const) if (deed[of]) was[of] = joined(was[of] ?? [], deed[of]);
				return true;
			}
			if (gone(deed) ? !gone(was) : (was.kind === 'laid' && !this.regains(deed, was)) || (was.kind === 'used' && holds(was.changes, deed.changes))) return false;
			if (!deed.changes.length && !deed.learnt.length) return true;
		}
		return false;
	}

	/** Puts what was moved, or used out of a bag, in with the last before it, if that was from and to the same place by the same work and neither taught anything: a deed teaches no more than its work does once. */
	private follows(deed: Deed): boolean {
		const was = this.owed.at(-1);
		if (!was || (was !== this.open && !this.loose.has(was)) || !alike(was, deed) || was.learnt.length || deed.learnt.length) return false;
		sums(was.changes, deed.changes);
		if (deed.came) was.came = joined(was.came ?? [], deed.came);
		return true;
	}

	/** Has what was laid down and found again never have been laid. Returns whether the rest may go before it. */
	private regains(found: Deed, laid: Deed): boolean {
		const all = (of: Deed, ref: string) => Math.abs(of.changes.find(([r]) => r === ref)?.[1] ?? 0);
		// What was found is only what was laid if it is of that pile.
		const pairs = met(found.again ?? [], laid.lain ?? []);
		const both = (of: Deed, ref: string) => (laid.lain || found.again ? pairs.reduce((n, p) => n + (p.lain[1] === ref ? p.n : 0), 0) : all(of, ref));
		const left = laid.changes.map(([ref, by]): [string, number] => [ref, by + Math.min(-by, both(found, ref))]).filter(([, by]) => by);
		const last = laid === this.owed.at(-1);
		if (!left.length && !last) return false;
		for (const { again, lain, n } of pairs) [again[2], lain[2]] = [again[2] - n, lain[2] - n];
		found.changes = found.changes.map(([ref, by]): [string, number] => [ref, by - Math.min(by, both(laid, ref))]).filter(([, by]) => by);
		laid.changes = left;
		for (const deed of [found, laid]) for (const of of ['lain', 'again'] as const) if (deed[of]) deed[of] = deed[of].filter(([, , n]) => n);
		if (!found.again?.length) delete found.again;
		// An arrow that broke there comes off that pile still.
		if (left.length) return !laid.lain?.some(([pile]) => found.again?.some(([of]) => of === pile));
		this.owed.pop();
		this.loose.delete(laid);
		this.last--;
		return true;
	}
}
const kinds = (again: readonly Part[] = []): string => JSON.stringify(again.map(([pile, ref, , look]) => [pile, ref, look]));
/** Whether two of a kind can be one deed: what comes off a pile is told by itself, as the zone may have refused to lay some of it, and so is what fell. */
const mixes = (a: Deed, b: Deed): boolean => !a.fell && !b.fell && kinds(a.again) === kinds(b.again) && [a, b].reduce((n, { again, lain }) => n + (again ?? lain ?? []).length, 0) <= PARTS;
/** Those that neither a pile nor the zone has count of. */
const unbacked = (strays: Stray[], piles: ReadonlyMap<string, unknown> | null): Stray[] => (piles ? strays.filter(({ pile }) => !isNamed(pile)) : strays);
/** That of whoever is played. */
export const tally = new Tally();
/** Puts what the player has where it can be had again. */
export const lays = <T>(does: () => T, pile?: string): T => tally.deed('laid', '', does, undefined, pile);
/** Takes up what lay about for the player alone, as `pile` if it is called anything. */
export const lifted = <T>(pile: string | undefined, does: () => T): T => (pile ? tally.deed('used', '', does, undefined, pile) : does());
/** Takes something from a place by the work of `by`, if any. Without one it is only found. */
export const takes = <T>(from: Source | null | undefined, does: () => T, by = '', pile?: string): T => (from ? tally.deed('moved', by, does, from, pile) : lifted(pile, does));

/**
 * A save's belongings and skills put right by the sheet and what is still owed to it. What is given stays as it is. `over` is what the
 * pack has no room for: it goes in `pack.thrown` before the count is opened, and so comes to lie at the player's feet. `had` is what the
 * save has there, `dealings` what it has of trades, and `strays` what lies about in it.
 */
export function mend(kept: ItemsKept, skills: Xp, sheet: Sheet, owes: readonly Deed[], had: readonly Some[] = [], dealings: Dealings = {}, strays: () => Stray[] = () => []): { kept: ItemsKept; skills: Xp; over: Some[]; settled: readonly number[] } {
	const pack = new Pack(structuredClone(kept));
	const lying = once(strays);
	const xp = { ...skills };
	const owed = uncovered(owes, sheet);
	pack.thrown.push(...structuredClone([...had]));
	const freed = unnames(owes.filter((d) => !owed.includes(d)), sheet, lying);
	const { owes: due, piles } = piled(sheet, owed) ?? { owes: owed, piles: null };
	const { went: lost, lacks, turned } = piles ? sorts(lying(), piles) : { went: [], lacks: [], turned: [] };
	const came = lost.map((s) => ({ ...s }));
	const known = [...[...picked(sheet), ...heaped(owes), ...lapsed(owes)].map((s) => ({ ...s })), ...came];
	const { settled, comes, got, swaps, went } = settles(pack, sheet, dealings, known, () => unbacked(lying(), piles));
	const laid = yields(pack, sheet, due, [...lacks, ...turned], [...got, ...came]);
	const lies = pack.thrown.splice(0);
	const { wrong, spare } = rights(pack, xp, sheet, due, [...known, ...lies], comes, plunder(lying, lost, freed));
	swapped(swaps, spare);
	// A bag that was never seen is not laid out for that alone, or each save would be another.
	return { kept: wrong || went || laid ? pack.kept : new Pack(structuredClone(kept)).kept, skills: xp, over: pack.thrown, settled };
}
