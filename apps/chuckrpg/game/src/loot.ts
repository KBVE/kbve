import { Vector3 } from 'three';
import { dice, type Spot } from './dungeon';
import { ARROW, BROKEN, PHOTO, type Ref, type Some } from './pack';
import { PRINTS } from './polaroid';
import type { Thing } from './lying';
import { tally, type Place } from './tally';
import { under, type Footing } from './walker';
import type { Prop } from './props';

/** How many may lie about. Past it, the oldest go of what does not stay. */
export const MOST = 60;
/** How near something comes to whoever walks by, and how near it is taken, in metres. */
const DRAWN = 1.5;
const TAKEN = 0.45;
/** For how long something lies there, as `LIES_MS` in zone/src/heaps.rs, and the last of that, in which it sinks away, in seconds. */
export const LIES = 30 * 60;
export const SINKS = 2;
/** What stays for good, as `STAYS` there: nobody can have a second one for the same horse, and a bounty without its ring is never paid nor off the list. */
export const STAYS: ReadonlySet<Ref> = new Set<Ref>(['horse-deed', 'outlaws-ring']);
/** Whether it has no end, as an arrow by itself has none, whether it stuck there or was thrown down. */
const endless = ({ ref, count = 1 }: { ref: Ref; count?: number }): boolean => STAYS.has(ref) || (count === 1 && (ref === ARROW || ref === BROKEN));
/** Whether what has lain there for so many seconds is there no more. */
export const expired = (of: { ref: Ref; count?: number }, lain = 0): boolean => lain >= LIES && !endless(of);
/** How long it is left alone, so that it is seen to fall first. */
const SETTLES = 0.6;
/** How high it hangs over the floor. */
export const HANGS = 0.16;

/** What chests may hold besides money, and what only a hidden one does. Named as often as it is likely. */
const GEAR: Ref[] = [
	...['leather-vest', 'leather-boots', 'leather-gloves', 'ranger-hood', 'leather-vest', 'leather-boots', 'leather-gloves', 'iron-gauntlets', 'buckler', 'round-shield', 'wooden-shield'],
	...['blue', 'green', 'red', 'yellow'].flatMap((dye) => [`${dye}-jacket`, `${dye}-trousers`, `${dye}-dress`]),
	...['leather-shoes', 'bycocket', 'long-cloak', 'hooded-cloak', 'chain-coif', 'chain-leggings', 'chain-gauntlets', 'chain-boots'],
] as Ref[];
const RICHES: Ref[] = [
	...['chain-mail', 'chain-mail', 'iron-gauntlets', 'crystal-sword', 'iron-shield', 'kite-shield', 'gold-plated-shield', 'knights-cape'],
	...['vanguard', 'blackened', 'verdant'].flatMap((metal) => [`${metal}-breastplate`, `${metal}-greaves`, `${metal}-gauntlets`, `${metal}-sabatons`, metal === 'vanguard' ? 'vanguard-helm' : `${metal}-barbute`]),
] as Ref[];
/** The staffs that a hidden chest may have beside the rest, and any other. Named as often as each is likely. */
const STAFFS: Record<'rich' | 'plain', Ref[]> = { rich: ['ember-staff', 'ember-staff', 'rime-staff', 'rime-staff', 'wardens-staff'], plain: ['ice-shard-wand', 'ice-shard-wand', 'ember-staff', 'rime-staff'] };
/** The rings and what hangs from a neck that a hidden chest may have, and any other. */
const JEWELS: Record<'rich' | 'plain', Ref[]> = { rich: ['sapphire-ring', 'amber-pendant', 'silver-ring', 'bone-ring', 'knucklebone-necklace'], plain: ['iron-band', 'iron-band', 'silver-ring', 'silver-ring', 'wolf-tooth-necklace', 'wolf-tooth-necklace', 'sapphire-ring', 'amber-pendant'] };
/** What the barrow folk were buried with, that necromancers want. */
const GRAVE: Ref[] = ['bone-ring', 'knucklebone-necklace'];
/** How many arrows there are in a sheaf at least, and how many more there may be. */
const SHEAF = [4, 6];
const FOOD: Ref[] = ['rations', 'bandage'];
/** Sold by nobody. */
const GOLDEN: Ref = 'golden-apple';

/** What a prop holds: the same each time, whoever breaks it. */
export function haul({ id, kind, rich }: Prop): Some[] {
	let seed = 0x811c9dc5;
	for (const c of id) seed = Math.imul(seed ^ c.charCodeAt(0), 0x01000193);
	const roll = dice(seed);
	const some = (ref: Ref, count: number): Some[] => (count > 0 ? [{ ref, count }] : []);
	/** One golden apple in so many, likewise rolled last. */
	const golden = (one: number): Some[] => some(GOLDEN, roll(one) ? 0 : 1);
	/** One print in so many. Rolled after the rest, so that it changes nothing else. */
	const photo = (one: number): Some[] => (roll(one) ? [] : [{ ref: PHOTO, count: 1, print: roll(PRINTS.length) }]);
	const sheaf = (one: number): Some[] => (roll(one) ? [] : [{ ref: ARROW, count: SHEAF[0] + roll(SHEAF[1]) }]);
	const oneOf = (of: Ref[], one: number): Some[] => (roll(one) ? [] : [{ ref: of[roll(of.length)], count: 1 }]);
	/** Outlaws' letters, one in so many, likewise rolled last. */
	const letter = (one: number): Some[] => some('ciphered-letter', roll(one) ? 0 : 1);
	if (kind === 'chest' && rich) return [...some('coin', 18 + roll(13)), ...some('potion', 1 + roll(2)), ...some(RICHES[roll(RICHES.length)], 1), ...some('vitality-potion', roll(2)), ...photo(2), ...sheaf(1), ...golden(3), ...oneOf(STAFFS.rich, 3), ...oneOf(JEWELS.rich, 2)];
	if (kind === 'chest') return [...some('coin', 5 + roll(8)), ...some('potion', roll(3) ? 0 : 1), ...some(GEAR[roll(GEAR.length)], roll(2)), ...photo(3), ...sheaf(2), ...golden(10), ...oneOf(STAFFS.plain, 14), ...oneOf(JEWELS.plain, 6), ...letter(5)];
	if (kind === 'shelf') return [...some('coin', roll(3) ? 0 : 1 + roll(4)), ...some('potion', roll(6) ? 0 : 1), ...photo(5), ...letter(9)];
	if (kind === 'rack') return some('coin', roll(3) ? 0 : 1 + roll(3));
	if (kind === 'coffin') return [...some('coin', roll(2) ? 0 : 2 + roll(5)), ...some(GEAR[roll(GEAR.length)], roll(14) ? 0 : 1), ...photo(8), ...some('bone', roll(2) ? 0 : 1 + roll(2)), ...oneOf(GRAVE, 25)];
	if (kind === 'bunk') return [...some('coin', roll(3) ? 0 : 1 + roll(5)), ...photo(4), ...letter(7)];
	if (kind === 'table') return some(FOOD[roll(FOOD.length)], roll(3) ? 0 : 1);
	if (kind === 'vase' || kind === 'jug') return some('coin', roll(3) ? 0 : 1 + roll(3));
	if (kind === 'crate' || kind === 'barrel') return [...some('coin', roll(3) ? 0 : 1 + roll(3)), ...some('potion', roll(12) ? 0 : 1), ...some(FOOD[roll(FOOD.length)], roll(8) ? 0 : 1), ...sheaf(9)];
	return [];
}

/** Where something that lies about came out of, and the action that had it out, if any. */
export type Origin = Place & { by?: string };
/** Has things be from a place, if the zone knows of that. */
export const out = (from: Place | null, all: readonly Some[], by?: string): (Some & { from?: Origin })[] => all.map((some) => ({ ...some, ...(from && { from: { kind: from.kind, id: from.id, ...(by && { by }) } }) }));

/** What is on one of the dead: of the `pile` where the player put it there, and else from that one. */
export const off = (from: Place | null, pile: string | undefined, all: readonly Some[]): ReturnType<typeof out> => tally.parted(pile, all).flatMap((one) => (one.pile ? [one] : out(from, [one])));

export interface Item {
	ref: Ref;
	/** How many of them it is. */
	count: number;
	print?: number;
	wear?: number;
	sigil?: Ref;
	/** None for what a player threw down. */
	from?: Origin;
	/** What it is to the zone, if it is there or on its way there. */
	of?: Thing;
	/** What it is called, if the player laid it for themselves alone. */
	pile?: string;
	/** Whether it is not for the player to take. */
	barred?: boolean;
	at: Vector3;
	speed: Vector3;
	age: number;
	/** Since when by `Drops.clock` it counts how long it lies there. */
	since: number;
	lying: boolean;
	/** Left alone until whoever threw it down, or had no room for it, has gone from it. */
	left: boolean;
}

/** In how many pieces at most a pile comes apart as it is thrown down, and how many piles at once still do: the zone keeps 200 of a character's. */
const PIECES = 3;
const PILES = 8;
export const pieces = (all: readonly Some[]): Some[] =>
	all.flatMap((some) => {
		const length = all.length > PILES ? 1 : Math.min(PIECES, some.count);
		return Array.from({ length }, (_, i) => ({ ...some, count: Math.floor((some.count + i) / length) }));
	});

/** What has been let fall and not yet picked up. */
export class Drops {
	readonly items: Item[] = [];

	/** `clock` goes on, in seconds, with whichever of those that share it is played in. */
	constructor(
		private readonly level: Pick<Footing, 'collide' | 'ground'>,
		readonly clock = { now: 0 },
	) {}

	/** Lets things fall every way, or throws them `toward` one, in metres a second. What is of no place that the zone knows is a pile of the player's. Returns what falls. */
	spill(at: Spot, high: number, what: readonly (Some & { from?: Origin; pile?: string })[], toward?: Spot): Item[] {
		const fell = tally.falls(what.filter(({ from, pile }) => !from && !pile));
		const all: Item[] = [];
		for (const { ref, count, print, wear, sigil, from, pile = from ? undefined : fell } of what)
			for (let i = 0; i < count; i++) this.fling(at, high, { ref, count: 1, print, wear, sigil, from, pile }, toward, all);
		this.trims();
		return all;
	}

	/** Throws each of these as one, however many it is, and as `things` has them for the zone, or as a `pile` of the player's own. */
	toss(at: Spot, high: number, what: readonly Some[], things: readonly Thing[], toward?: Spot, pile?: string): void {
		what.forEach((some, i) => this.fling(at, high, { ...some, of: things[i], pile }, toward));
		this.trims();
	}

	private fling(at: Spot, high: number, what: Pick<Item, 'ref' | 'count' | 'print' | 'wear' | 'sigil' | 'from' | 'of' | 'pile'>, toward?: Spot, all: Item[] = []): void {
		const [a, fast] = [Math.random() * Math.PI * 2, (0.4 + Math.random() * 1.1) * (toward ? 0.25 : 1)];
		const item: Item = { ...what, at: new Vector3(at.x, high, at.z), speed: new Vector3(Math.cos(a) * fast + (toward?.x ?? 0), 1.5 + Math.random() * 1.5, Math.sin(a) * fast + (toward?.z ?? 0)), age: 0, since: this.clock.now, lying: false, left: !!toward };
		this.items.push(item);
		all.push(item);
	}

	/** The zone sees to how much there is of what it has, and what it has no more sinks by itself. */
	private trims(): void {
		const all = this.items.filter(({ of, barred, ref }) => !of && !barred && !STAYS.has(ref));
		for (const item of all.slice(0, Math.max(0, all.length - MOST))) this.take(item);
	}

	/** Has what the zone tells of lie where that is. */
	show(of: Thing, { x, y, z }: { x: number; y: number; z: number }, how: Pick<Item, 'left' | 'barred'>): void {
		const { ref, count, print, wear, sigil } = of;
		this.items.push({ ref, count, print, wear, sigil, of, at: new Vector3(x, y + HANGS, z), speed: new Vector3(), age: 0, since: this.clock.now, lying: false, ...how });
	}

	/** Has one lie where it was, on the floor under that, where it has been for `lain` seconds. */
	lay(ref: Ref, at: Spot & { y?: number }, print?: number, wear?: number, sigil?: Ref, from?: Origin, count = 1, pile?: string, lain = 0): void {
		this.items.push({ ref, count, print, wear, sigil, from, pile, at: new Vector3(at.x, under(this.level, at) + 0.3, at.z), speed: new Vector3(), age: 0, since: this.clock.now - lain, lying: false, left: false });
	}

	/** Takes one away. Returns whether it was still there. */
	take(item: Item): boolean {
		const n = this.items.indexOf(item);
		if (n >= 0) this.items.splice(n, 1);
		return n >= 0;
	}

	/** Has one that is there no more sink away, for nobody to take. */
	sinks(item: Item): void {
		Object.assign(item, { of: undefined, barred: true, since: this.clock.now - LIES + SINKS });
	}

	/** For how long it has lain there, in seconds. */
	lain = ({ since }: Item): number => this.clock.now - since;

	/** How far it has sunk away, 0 to 1. The zone says when what it has goes. */
	sunk(item: Item): number {
		if (item.of || (endless(item) && !item.barred)) return 0;
		return Math.min(1, Math.max(0, (this.lain(item) - LIES) / SINKS + 1));
	}

	/** What it lay on may be gone. */
	stir(): void {
		for (const i of this.items) i.lying = false;
	}

	/** Moves everything, and returns what `who` has now picked up: each thing they came upon that `takes` says they have room for. */
	update(dt: number, who: { x: number; y: number; z: number }, takes: (ref: Ref, print: number | undefined, wear: number | undefined, sigil: Ref | undefined, from: Origin | undefined, item: Item) => boolean = () => true): Ref[] {
		const taken: Ref[] = [];
		let over = false;
		this.clock.now += dt;
		for (const item of this.items) {
			const { at, speed } = item;
			item.age += dt;
			const far = Math.hypot(who.x - at.x, who.z - at.z);
			const level = Math.abs(at.y - who.y) < 1.2;
			if (far > DRAWN) item.left = false;
			// Before they can take it: its time may have run out while they were elsewhere.
			if (this.sunk(item) === 1) {
				item.age = Infinity;
				over = true;
				continue;
			}
			if (item.age > SETTLES && far < DRAWN && level && !item.left && !item.barred) {
				if (far < TAKEN) {
					if (!takes(item.ref, item.print, item.wear, item.sigil, item.from, item)) {
						item.left = true;
						continue;
					}
					taken.push(item.ref);
					item.age = Infinity;
					continue;
				}
				const pull = Math.min(1, (dt * 5) / far);
				at.x += (who.x - at.x) * pull;
				at.z += (who.z - at.z) * pull;
				item.lying = false;
				// Nor does it sink from under their hand.
				item.since = Math.max(item.since, this.clock.now - LIES + SINKS);
			}
			if (item.lying) continue;
			speed.y -= 9.8 * dt;
			at.addScaledVector(speed, dt);
			this.level.collide(at, 0.08, at.y);
			const floor = this.level.ground(at, 0, at.y + 0.05) + HANGS;
			if (at.y > floor) continue;
			at.y = floor;
			if (speed.y > -1) {
				speed.set(0, 0, 0);
				item.lying = true;
			} else speed.set(speed.x * 0.5, -speed.y * 0.4, speed.z * 0.5);
		}
		if (taken.length || over) this.items.splice(0, Infinity, ...this.items.filter((i) => i.age < Infinity));
		return taken;
	}
}
