/** What lies on the ground as the zone holds it, which all who are near share, and what of the player's is on its way there. */
import type { Vector3 } from 'three';
import type { Arrow, Arrows } from './arrows';
import { CELL, SPAN, type Spot } from './dungeon';
import type { Game, In } from './game';
import { aboard } from './lift';
import { LIES, STAYS, expired } from './loot';
import { ARROW, BROKEN, TORCH, isItem, own, type Some } from './pack';
import { high, type Save } from './save';
import { isSigil } from './sigil';
import { levelOf } from './stairs';
import { PAGE, lays, tally, type Lies } from './tally';
import { words } from './words';

type Place = (typeof In)[number];
const PLACES: readonly Place[] = ['dungeon', 'valley'];

/** How many things may be in one heap, and how far from the first of them each lies at most, in metres. */
const MOST = 32;
const TOGETHER = 2;
/** How far from the player something is laid where the zone knows of it, and an arrow, in metres; and for how long it counts where they let go of it, in seconds. The zone allows a little more. */
const REACH = { any: 14, arrow: 55 };
const BEEN = 50;
/** How near one who takes something has to be, in metres. */
const BESIDE = 5;
/** From how near another player may have taken what is gone, in metres, as `TAKES` in zone/src/heaps.rs, and for how much less than it lies the page may have known of it, in seconds. */
const TAKERS = 6;
const LATE = 5;
/** How high over the floor something is told to lie at most, in metres: what sticks further up is seen at the foot of it by all others. */
const HIGH = 2;
/** How long something waits to be where the zone can be told of it, and for the rest of what it was thrown with to lie still, in seconds. */
const WAITS = 10;
const RESTS = 3;
/** How often all of it is looked at, and how long after a welcome the zone may take to tell of the rest, in seconds. */
const EVERY = 0.1;
const TELLS = 2;
/** From how near what the zone told of is seen, and how much further off it is no more, in metres. */
const [SEEN, KEEPS] = [60, 10];
/** How many things in heaps are drawn at most, the nearest heaps first, and how many more of those that are drawn already. */
export const DRAWS = 150;
const MORE = 30;
/** How far from where another player's arrow flew to the zone may have it lie, in metres, and for how long that is waited for, in seconds. */
const ASTRAY = 2.5;
const LANDS = 3;

/** What was laid together. `id` is empty until the zone has told of it; `page` and `seq` are the deed that laid it, 0 where that is somebody else's. */
export interface Heap {
	id: string;
	page: number;
	seq: number;
	by: number;
	at: { x: number; y: number; z: number };
	place: Place;
	things: Map<number, Thing>;
	/** For how much longer it is waited for, once there is a new line. */
	stale: number | null;
	/** Since when the page knows of it. */
	since: number;
	/** Whether the zone said that it is there no more. */
	over?: boolean;
}

/** One pile that lies on the ground, or is on its way there and still the player's. */
export interface Thing extends Some {
	/** Null while it is on its way. */
	heap: Heap | null;
	number: number;
	/** How many the zone has told of, and what the player has taken of them that it has not answered. */
	told: number;
	takes: { page: number; seq: number; count: number }[];
	/** What it was let go of with, where, and how long ago. */
	group: number;
	from: Spot;
	age: number;
	/** How long it has been where the zone cannot be told of it, and how long it has lain still. */
	waits: number;
	rests: number;
	/** Where it was last seen. */
	last: Seen | null;
	/** Whether the player took the last of it, and whether they were refused it. */
	took?: boolean;
	refused?: boolean;
}

/** What is seen of a thing. */
interface Seen {
	place: Place;
	at: Vector3;
	still: boolean;
	broken: boolean;
	gone(): void;
}

const far = (a: Spot, b: Spot): number => Math.hypot(a.x - b.x, a.z - b.z);
const shot = ({ ref }: Some): boolean => ref === ARROW || ref === BROKEN;

/** One line of `ZoneClient.lies`: what is in a heap, by number, or nothing where it is gone. What a page older than the zone has no row of is left out. */
export function told(line: string): Pick<Heap, 'id' | 'by' | 'page' | 'seq' | 'at' | 'place'> & { items: Map<number, Some> } {
	const [id, by, page, seq, below, x, y, z, all] = line.split('\t');
	const items = new Map<number, Some>();
	for (const one of (all ?? '').split(';').filter(Boolean)) {
		const [number, ref, count, wear, print, sigil] = one.split(':');
		if (!isItem(ref) || (sigil && !isSigil(sigil))) continue;
		items.set(Number(number), { ref, count: Number(count), ...(Number(wear) && { wear: Number(wear) }), ...(print && { print: Number(print) }), ...(sigil && { sigil: sigil as Some['ref'] }) });
	}
	return { id: id === '0' ? '' : id, by: Number(by), page: Number(page), seq: Number(seq), place: below === '1' ? 'dungeon' : 'valley', at: { x: Number(x), y: Number(y), z: Number(z) }, items };
}

/** What lies about for the player alone, as a save has it, with how `high` each lies if that is asked: the zone has the rest. Torches that burn on the floor or in a fist lie unlit. */
export function strewn({ arrows, brands, drops }: Pick<Game, 'arrows' | 'brands' | 'drops'>, high = false): Save['drops'] {
	const spot = ({ x, y, z }: Vector3) => ({ x, ...(high && { y }), z });
	return [
		...drops.items.filter((item) => !item.of && !item.barred && !expired(item, drops.lain(item))).map((item) => {
			const { ref, print, wear, sigil, from, count, pile, at } = item;
			return { ref, print, wear, sigil, from, ...(pile && { pile }), ...(count > 1 && { count }), lain: drops.lain(item), at: spot(at) };
		}),
		...brands.all.filter(({ of }) => !of).map(({ glow, pile }) => ({ ref: TORCH, ...(pile && { pile }), at: spot(glow.at) })),
		...arrows.list.filter(({ of }) => !of).map(({ at, broken, pile }) => ({ ref: broken ? BROKEN : ARROW, ...(pile && { pile }), at: spot(at) })),
	];
}

/** Lays what a save has as `strewn` had it. A pile of arrows is one thing, as only single ones stick. */
export function strews({ arrows, drops }: Pick<Game, 'arrows' | 'drops'>, ground: (at: Save['drops'][number]['at']) => number, all: Save['drops'] = []): void {
	for (const { ref, print, wear, sigil, from, count, lain, pile, at } of all) {
		if ((count ?? 1) === 1 && ((ref === ARROW && !from) || ref === BROKEN)) arrows.lay(at, ref === BROKEN, ground(at), undefined, pile);
		else drops.lay(ref, at, print, wear, sigil, from, count, pile, lain);
	}
}

/** The same, but what lay at a height waits until the floors there are `known`. `run` lays what waits no more, `left` is the rest, and `adds` has more wait. */
export function relays(of: Pick<Game, 'arrows' | 'drops'>, ground: Parameters<typeof strews>[1], known: (at: Spot) => boolean, all: Save['drops'] = []): { run: () => void; left: () => Save['drops']; waits: () => Save['drops']; adds: (more: Save['drops']) => void } {
	let left = all;
	const { clock } = of.drops;
	const began = clock.now;
	const aged = (some: Save['drops']) => (clock.now > began ? some.map((one) => ({ ...one, lain: (one.lain ?? 0) + clock.now - began })) : some);
	const run = () => {
		if (!left.length) return;
		const ready = left.filter(({ at }) => at.y === undefined || known(at));
		if (!ready.length) return;
		left = left.filter((one) => !ready.includes(one));
		strews(of, ground, aged(ready));
	};
	run();
	// In place, as a trade that is being settled may hold on to the list.
	const waits = () => {
		for (const one of [...left]) if (expired(one, (one.lain ?? 0) + clock.now - began)) left.splice(left.indexOf(one), 1);
		return left;
	};
	// It has waited from now on, and not since the rest came to.
	const adds = (more: Save['drops']) => {
		left.push(...more.map((one) => ({ ...one, ...(clock.now > began && { lain: (one.lain ?? 0) + began - clock.now }) })));
		run();
	};
	return { run, left: () => aged(waits()), waits, adds };
}

/** Has what others shot be seen once, now that the zone says where it lies: `flown` are theirs in the place the player is in. */
export function lands({ landed }: Pick<Lying, 'landed'>, flown: Pick<Arrows, 'list' | 'take'> | null | undefined, dt: number): void {
	for (const one of [...landed]) {
		const off = (a: Arrow) => far(a.at, one.at);
		const [same] = (flown?.list ?? []).filter((a) => (a.held || a.body) && off(a) < ASTRAY).sort((a, b) => off(a) - off(b));
		if (same) flown!.take(same);
		if (same || (one.for += dt) > LANDS) landed.splice(landed.indexOf(one), 1);
	}
}

export class Lying {
	/** The place whose ground the zone tells of now, or null while there is no line. */
	on: Place | null = null;
	/** Arrows of others that have come to lie: where, and for how long that has been known. */
	readonly landed: { at: Spot; for: number }[] = [];
	private readonly heaps = new Set<Heap>();
	/** What the last things that were let go of are called, if they are the player's alone. */
	pile: string | undefined;
	private groups = 0;
	private since = 0;

	constructor(private readonly game: Game) {
		tally.heard = (page, ack, refused) => this.answered(page, ack, refused);
		tally.relays = (all) => {
			const { drops, due, feet, lies, outside } = this.game;
			const { x, z } = due ?? feet;
			if (outside && lies.valley.relays) return lies.valley.relays(all.map(({ pile, some }) => ({ ...some, pile, at: { x, y: high(this.game), z } })));
			for (const { pile, some: { ref, count, print, wear, sigil } } of all) drops.lay(ref, feet, print, wear, sigil, undefined, count, pile);
		};
	}

	/** Whether what is let go of here comes to lie where the zone holds it. */
	get shares(): boolean {
		return tally.counts && tally.tells !== null && this.on === (this.game.outside ? 'valley' : 'dungeon');
	}

	/** Has the player let go of things, by what `does` takes them out of the pack. Returns what each is to the zone, or none where that has no ground here: then they are laid there for the player alone. */
	lets(all: readonly Some[], does: () => unknown, from: Spot = this.game.feet): Thing[] {
		if (!this.shares) {
			this.pile = tally.counts ? tally.calls() : undefined;
			lays(does, this.pile);
			return [];
		}
		this.pile = undefined;
		does();
		const { pack } = this.game;
		const group = ++this.groups;
		const things = all.map((some): Thing => ({ ref: some.ref, count: some.count, ...own(some), heap: null, number: 0, told: 0, takes: [], group, from: { x: from.x, z: from.z }, age: 0, waits: 0, rests: 0, last: null }));
		pack.aloft.push(...things);
		return things;
	}

	/** Whether the player may have one, if there is a line. */
	readonly open = ({ heap }: Thing): boolean => !heap || tally.counts;

	/** Whether it is one the player laid. */
	readonly mine = ({ heap }: Thing): boolean => !heap || heap.page !== 0;

	/** Whether somebody else than the player may take one for them, or from them. */
	readonly near = (thing: Thing, at: Spot): boolean => this.mine(thing) && (!thing.heap || (this.shares && far(thing.heap.at, at) < BESIDE));

	/** Takes one, or as many of it as `adds` does not return, into the pack or into `bag`. Returns how many are left there, or null if none may be taken. */
	take(thing: Thing, adds: (count: number) => number, bag?: string): number | null {
		const { heap } = thing;
		const { aloft, news } = this.game.pack;
		if (!heap) {
			const n = aloft.indexOf(thing);
			if (n < 0) return null;
			aloft.splice(n, 1);
			thing.count = adds(thing.count);
			if (thing.count) aloft.push(thing);
			return thing.count;
		}
		if (!this.open(thing)) return null;
		if (!this.shares || this.on !== heap.place) {
			news.push(words('online.apart'));
			return null;
		}
		if (!this.heaps.has(heap) || heap.stale !== null || !thing.count) return null;
		let took = 0;
		const own = heap.page === PAGE;
		const from: Lies = { kind: 'lying', id: own ? '' : heap.id, page: own ? heap.page : 0, seq: own ? heap.seq : 0, number: thing.number };
		const seq = tally.lifts(from, thing, () => (took = thing.count - adds(thing.count)), bag);
		if (seq !== null) thing.takes.push({ page: PAGE, seq, count: took });
		thing.count = left(thing);
		thing.took = took > 0 && !thing.count;
		return thing.count;
	}

	/** Has one go to somebody else than the player, so that it is where the zone knows of no place. Returns whether it could. */
	leaves(thing: Thing): boolean {
		const { aloft } = this.game.pack;
		const held = thing.heap ? { ref: thing.ref, count: 0 } : thing;
		const adds = (count: number) => {
			held.count = count;
			aloft.push(held);
			return 0;
		};
		if (thing.heap && this.take(thing, adds) === null) return false;
		if (aloft.includes(held)) lays(() => aloft.splice(aloft.indexOf(held), 1));
		return true;
	}

	/** Takes in what the zone has told, whose lines `ZoneClient.lies` has. */
	hears(lines: readonly string[]): void {
		const owed = lines.length ? tally.takes : [];
		for (const line of lines) {
			if (line === 'anew') {
				for (const heap of this.heaps) if (heap.id) heap.stale = TELLS;
				continue;
			}
			const { items, ...of } = told(line);
			let heap = [...this.heaps].find((h) => (of.id && h.id === of.id) || (of.page && h.page === of.page && h.seq === of.seq));
			if (!items.size) {
				if (heap) {
					heap.over = true;
					this.heaps.delete(heap);
				}
				continue;
			}
			if (!heap) this.heaps.add((heap = { ...of, things: new Map(), stale: null, since: Date.now() }));
			else Object.assign(heap, { id: of.id, by: of.by, stale: null });
			for (const thing of heap.things.values()) thing.told = 0;
			for (const [number, some] of items) {
				const had = heap.things.get(number);
				const takes = owed.flatMap(({ page, seq, from, changes }) => {
					const { id, ...at } = from as Lies;
					const same = at.number === number && (id ? id === of.id : at.page === of.page && at.seq === of.seq);
					return same ? [{ page, seq, count: changes[0][1] }] : [];
				});
				if (had) {
					Object.assign(had, { told: some.count, takes });
					if (left(had)) had.took = false;
				}
				else heap.things.set(number, { ...some, heap, number, told: some.count, takes, group: 0, from: of.at, age: 0, waits: 0, rests: 0, last: null });
			}
		}
	}

	/** The line is gone. A guest, who is told nothing of what they missed, sees none of it any more. */
	parts(): void {
		this.on = null;
		if (!tally.counts) this.heaps.clear();
	}

	/** Returns whether something the player was refused lies there still. */
	private answered(page: number, ack: number, refused: readonly number[]): boolean {
		let still = false;
		for (const heap of this.heaps) {
			if (heap.page === page && refused.includes(heap.seq)) this.heaps.delete(heap);
			for (const thing of heap.things.values()) {
				const [no] = thing.takes.filter((t) => t.page === page && refused.includes(t.seq));
				thing.takes = thing.takes.filter((t) => t.page !== page || (t.seq > ack && !refused.includes(t.seq)));
				if (!no) continue;
				thing.refused = true;
				if (left(thing)) thing.took = false;
				still ||= left(thing) >= no.count;
			}
		}
		return still;
	}

	/** Lays what has come to lie, and has what is seen be as the zone tells. */
	update(dt: number): void {
		this.since += dt;
		if (this.since < EVERY) return;
		const gone = this.since;
		this.since = 0;
		const seen = this.seen();
		const { aloft } = this.game.pack;
		for (const [thing, is] of seen) if (thing.heap ? !this.heaps.has(thing.heap) : !aloft.includes(thing)) (thing.heap?.over ? this.ends(thing, is) : is.gone());
		// What is agreed to may be another's already, and must not go from here to the zone's ground as the player's.
		const waits = tally.dealt !== null;
		const groups = new Map<number, Thing[]>();
		for (const thing of aloft as Thing[]) {
			const { last } = thing;
			thing.last = seen.get(thing) ?? (last && { ...last, still: true });
			thing.age += gone;
			thing.waits = this.tells(thing) ? 0 : thing.waits + gone;
			thing.rests = thing.last?.still ?? true ? thing.rests + gone : 0;
			groups.set(thing.group, [...(groups.get(thing.group) ?? []), thing]);
		}
		for (const all of groups.values()) {
			this.owns(all.filter(({ waits }) => waits > WAITS), seen);
			const ready = all.filter((t) => t.waits <= WAITS && this.tells(t) && t.rests && !this.moves(t));
			if (!waits && (ready.length === all.length || ready.some(({ rests }) => rests > RESTS))) this.lay(ready, seen);
		}
		const near = this.nearest(seen);
		for (const heap of this.heaps) {
			if (heap.stale !== null && this.on && (heap.stale -= gone) <= 0) this.heaps.delete(heap);
			for (const thing of heap.things.values()) this.shows(thing, seen.get(thing), near.has(heap));
		}
	}

	/** The heaps that are drawn if they are near enough. Those of the place the player is not in stay as they are. */
	private nearest(seen: ReadonlyMap<Thing, Seen>): Set<Heap> {
		const { feet, outside } = this.game;
		const [here, near]: [[number, Heap][], Set<Heap>] = [[], new Set()];
		for (const heap of this.heaps) {
			if ((heap.place === 'valley') === outside) here.push([far(heap.at, feet), heap]);
			else near.add(heap);
		}
		let many = 0;
		for (const [, heap] of here.sort(([a], [b]) => a - b)) {
			const things = [...heap.things.values()].filter(left);
			many += things.length;
			if (many <= DRAWS + (things.some((t) => seen.has(t)) ? MORE : 0)) near.add(heap);
		}
		return near;
	}

	/** Whether the zone can be told of the ground it is on. */
	private tells(thing: Thing): boolean {
		return this.shares && (!thing.last || thing.last.place === this.on);
	}

	/** Whether it goes on to another level with the player, who is on the same stairs or in the same lift. */
	private moves({ last }: Thing): boolean {
		const { feet, warren } = this.game;
		if (last?.place !== 'dungeon') return false;
		const [on, by] = [last.at, feet].map(({ x, z }) => warren.stair(Math.floor(x / CELL), Math.floor(z / CELL)));
		if (on && by && on.from >= 0 && on.x === by.x && on.z === by.z) return true;
		const { shaft } = warren;
		const level = levelOf(Math.floor(feet.x / SPAN));
		return !!shaft && aboard(shaft, level, last.at) && aboard(shaft, level, feet);
	}

	private lay(all: Thing[], seen: ReadonlyMap<Thing, Seen>): void {
		const { feet, lies } = this.game;
		while (all.length) {
			const at = all[0].last?.at ?? { ...all[0].from, y: feet.y };
			const near = all.filter((t) => far(t.last?.at ?? t.from, at) < TOGETHER).slice(0, MOST);
			all = all.filter((t) => !near.includes(t));
			const reach = near.every(shot) ? REACH.arrow : REACH.any;
			const known = far(at, feet) < reach || near.every(({ age, from }) => age < BEEN && far(at, from) < reach);
			if (!known || near.some(({ ref }) => tally.shy.has(ref))) {
				this.owns(near, seen);
				continue;
			}
			tally.deed('used', '', () => {
				for (const thing of near) if (thing.last?.broken) thing.ref = BROKEN;
			});
			const place = near[0].last?.place ?? this.on!;
			const floor = lies[place].ground.ground(at, 0, at.y + 0.05);
			const y = Math.max(floor, Math.min(at.y, floor + HIGH));
			const seq = tally.heaps(near, [at.x, y, at.z], place === 'dungeon');
			const heap: Heap = { id: '', page: PAGE, seq, by: 0, at: { x: at.x, y, z: at.z }, place, things: new Map(), stale: null, since: Date.now() };
			this.heaps.add(heap);
			near.forEach((thing, i) => {
				Object.assign(thing, { heap, number: i + 1, told: thing.count });
				heap.things.set(i + 1, thing);
			});
		}
	}

	/** Has things lie where they are for the player alone. */
	private owns(all: readonly Thing[], seen: ReadonlyMap<Thing, Seen>): void {
		if (!all.length) return;
		const pile = tally.calls();
		const { aloft } = this.game.pack;
		lays(() => {
			for (const thing of all) aloft.splice(aloft.indexOf(thing), 1);
		}, pile);
		for (const thing of all) (seen.get(thing) as Figure | undefined)?.frees(pile);
	}

	/** Has one that the zone has no more be seen to sink, unless it was taken. The zone does not say which: what has lain there for its time was not, and of the rest what nobody was near. */
	private ends(thing: Thing, is: Figure): void {
		const old = Date.now() - thing.heap!.since > (LIES - LATE) * 1000;
		if (thing.took || STAYS.has(thing.ref) || (!old && this.game.others.some((o) => far(o, is.at) < TAKERS))) is.gone();
		else is.sinks();
	}

	private shows(thing: Thing, is: Figure | undefined, near: boolean): void {
		const { game } = this;
		const { at, place } = thing.heap!;
		thing.count = left(thing);
		const off = far(at, game.feet);
		if (is && !thing.count) return this.ends(thing, is);
		if (is && (!near || off > SEEN + KEEPS)) return is.gone();
		if (is || !thing.count || !near || off > SEEN || this.on !== place) return;
		const { arrows, drops, ground } = game.lies[place];
		if (shot(thing) && !this.mine(thing)) this.landed.push({ at, for: 0 });
		if (shot(thing) && thing.count === 1 && !arrows.full) return arrows.lay(at, thing.ref === BROKEN, ground.ground(at, 0, at.y + 0.05), thing);
		// Each beside the rest, as nobody knows where in the heap it lies.
		const [a, r] = [thing.number * 2.4, 0.22 * Math.sqrt(thing.number - 1)];
		drops.show(thing, { x: at.x + Math.cos(a) * r, y: at.y, z: at.z + Math.sin(a) * r }, { left: !!thing.refused, barred: !this.open(thing) });
	}

	/** All that is seen of what the zone has or is to have. */
	private seen(): Map<Thing, Figure> {
		const all = new Map<Thing, Figure>();
		for (const place of PLACES) {
			const { arrows, brands, drops } = this.game.lies[place];
			for (const item of drops.items) {
				if (!item.of) continue;
				item.count = item.of.count;
				const { count } = item;
				all.set(item.of, { place, at: item.at, still: item.lying, broken: false, gone: () => void drops.take(item), sinks: () => drops.sinks(item), frees: (pile) => Object.assign(item, { of: undefined, count, pile, since: drops.clock.now }) });
			}
			for (const a of arrows.list) if (a.of) all.set(a.of, { place, at: arrows.middle(a), still: a.held ? arrows.frees(a) : !!a.body?.still, broken: a.broken, gone: () => arrows.take(a), sinks: () => arrows.take(a), frees: (pile) => Object.assign(a, { of: undefined, pile }) });
			for (const b of brands.all) if (b.of) all.set(b.of, { place, at: b.body?.points[0].at ?? b.glow.at, still: b.rests, broken: false, gone: () => brands.remove(b), sinks: () => brands.remove(b), frees: (pile) => Object.assign(b, { of: undefined, pile }) });
		}
		return all;
	}
}

interface Figure extends Seen {
	/** Has it be seen no more as the zone's, but as that pile. */
	frees(pile: string): void;
	/** Has it be seen to go. */
	sinks(): void;
}

/** How many there are of it but for what the player took. */
const left = ({ told, takes }: Thing): number => Math.max(0, told - takes.reduce((n, { count }) => n + count, 0));
