import type { Spot } from './dungeon';
import type { Kind } from './figures';
import { heading } from './heading';
import { raids } from './raid';
import type { Warren } from './warren';

/** How near a place is when whoever keeps it is there, and how far off they are let go: both past the fog. */
export const COMES = 27;
export const GOES = 34;
/** The same for a raider, who is out in the open: within how far the zone tells of one. */
export const SIGHT = 80;
export const LEAVES = 88;
/** How many may be about at once; the nearest come first. */
export const MOST = 10;

/** How many blocks in a hundred the dead keep. */
const DEAD = 50;

/** Where someone stands, and what has been done to them. */
export interface Dweller {
	id: string;
	kind: Kind;
	at: Spot;
	yaw: number;
	/** The limbs they have lost, and the health of those they have not. */
	gone: number;
	health?: Record<string, number>;
	/** Which portrait they were woken with, if they were. */
	print?: number;
}

/** Whether there is a place at all: what was not a number is nothing in a save. */
export const placed = ({ at }: { at: Spot }): boolean => Number.isFinite(at?.x) && Number.isFinite(at?.z);
/** One from a save as they can go on, at `by` if they have no place of their own. */
export const sound = (who: Dweller, by: Spot): Dweller => ({ ...who, at: placed(who) ? who.at : { ...by }, yaw: heading(who.yaw) });

/** Who has been met, as a save has them. */
export interface HauntsKept {
	dead: string[];
	changed: Dweller[];
}

/** Who lives where in a warren. Its blocks come back the same; this holds what has changed. */
export class Haunts {
	private readonly dead = new Set<string>();
	private readonly changed = new Map<string, Dweller>();

	constructor(
		private readonly warren: Pick<Warren, 'near' | 'block'>,
		kept?: HauntsKept,
	) {
		for (const id of kept?.dead ?? []) this.dead.add(id);
		for (const who of kept?.changed ?? []) this.changed.set(who.id, who);
	}

	/** As they would be if those in `here` were let go now. */
	keep(all: { who: Dweller; dead: boolean }[]): HauntsKept {
		const here = all.filter(({ who }) => !raids(who.id));
		const met = new Set(here.map(({ who }) => who.id));
		return {
			dead: [...this.dead, ...here.filter((h) => h.dead).map((h) => h.who.id)],
			changed: [...[...this.changed.values()].filter((w) => !met.has(w.id)), ...here.filter((h) => !h.dead).map((h) => h.who)],
		};
	}

	/** The nearest who should be there and are neither in `here` nor in `but`, if there is room for them. */
	next(at: Spot, here: ReadonlySet<string>, but: Pick<ReadonlySet<string>, 'has'> = here): Dweller | null {
		if (here.size >= MOST) return null;
		let [best, least]: [Dweller | null, number] = [null, COMES];
		const consider = (who: Dweller) => {
			const far = Math.hypot(who.at.x - at.x, who.at.z - at.z);
			if (far < least && !here.has(who.id) && !but.has(who.id)) [best, least] = [who, far];
		};
		// Where they were left, which need not be the block they come from.
		for (const who of this.changed.values()) consider(who);
		for (const { bx, bz } of this.warren.near(at, COMES))
			this.warren.block(bx, bz).foes.forEach((post, i, [first]) => {
				const id = `${bx},${bz},${i}`;
				if (!this.dead.has(id) && !this.changed.has(id)) consider({ id, kind: keeps(first), at: post, yaw: turn(post), gone: 0 });
			});
		return best;
	}

	/** Has everyone as they were laid out. */
	forget(): void {
		this.dead.clear();
		this.changed.clear();
	}

	/** Has one be dead wherever they fell, or live again. */
	fall(id: string): void {
		if (raids(id)) return;
		this.dead.add(id);
		this.changed.delete(id);
	}

	/** Whether one is dead and gone. */
	fell(id: string): boolean {
		return this.dead.has(id);
	}

	/** Whether one was let go somewhere else than where they were laid out. */
	left(id: string): boolean {
		return this.changed.has(id);
	}

	rise(id: string): void {
		this.dead.delete(id);
	}

	/** Lets someone go as they are, or for good. */
	leave(who: Dweller, dead: boolean): void {
		// A raider lives nowhere here.
		if (raids(who.id)) return;
		if (!dead) return void this.changed.set(who.id, who);
		this.dead.add(who.id);
		this.changed.delete(who.id);
	}
}

/** Who keeps a block, by where the first of them stands: one kind, since they do not live together. */
export function keeps({ x, z }: Spot): Kind {
	const n = Math.sin(x * 78.233 + z * 37.719 + 3.1) * 43758.5453;
	return (n - Math.floor(n)) * 100 < DEAD ? 'skeleton' : 'bandit';
}

/** One in so many of those who live in the dungeon has a bow. */
const ARCHERS = 3;

/** How many arrows there are to be had from one at least, and how many more there may be. */
const QUIVER = [3, 5];

function hash(id: string): number {
	let n = 0x811c9dc5;
	for (const c of id) n = Math.imul(n ^ c.charCodeAt(0), 0x01000193);
	return (n ^ (n >>> 15)) >>> 0;
}

/** Whether someone has a bow: always the same, by their name. */
export const archer = (id: string): boolean => /^-?\d+,-?\d+,\d+$/.test(id) && hash(id) % ARCHERS === 0;

/** How many arrows they leave: always the same too. */
export const quiverful = (id: string): number => QUIVER[0] + (Math.floor(hash(id) / ARCHERS) % QUIVER[1]);

/** Which way someone at a post faces: any, but always the same. */
function turn({ x, z }: Spot): number {
	const n = Math.sin(x * 12.9898 + z * 78.233) * 43758.5453;
	return (n - Math.floor(n)) * Math.PI * 2;
}
