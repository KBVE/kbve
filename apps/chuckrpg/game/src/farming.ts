import { DAY } from './clock';
import { ease } from './craft';
import type { Ref } from './pack';
import { itemdb } from './rows';
import { action, type Action } from './skill';
import { TILTH } from './valley';

/** What can be sown, by the row that says how it grows. */
export const CROPS = ['greens', 'carrot', 'wheat'] as const;
export type Crop = (typeof CROPS)[number];
export const grows = (crop: Crop) => itemdb[crop].crop;
/** Whatever is sown, reaped or turned up. */
export const FARMED: ReadonlySet<string> = new Set([...CROPS, ...CROPS.flatMap((c) => [grows(c).seed_ref, grows(c).yield_ref]), ...(['till-earth', 'draw-honeycomb'] as const).flatMap((a) => action('farming', a).outputs ?? []).map((o) => o.item_ref)]);

/** The plot, whose rows go along z, and how it is laid out: its beds each way, how far apart their middles are, how long a furrow is, how far its two furrows are to either side of a bed's middle, and how far apart plants stand, in metres. */
export const GARDEN = { x: TILTH.x, z: TILTH.z, across: 3, along: 2, wide: 1.45, deep: 1.7, long: 1.2, aside: 0.3, apart: 0.4 };
export const BEDS = GARDEN.across * GARDEN.along;
/** How many plants a furrow has, and a bed. */
export const EACH = 3;
export const HOLES = EACH * 2;
/** The middle of a bed. */
export const middle = (bed: number) => ({ x: GARDEN.x + ((bed % GARDEN.across) - (GARDEN.across - 1) / 2) * GARDEN.wide, z: GARDEN.z + (Math.floor(bed / GARDEN.across) - (GARDEN.along - 1) / 2) * GARDEN.deep });
/** Where a plant of a bed stands: the first furrow's, then the second's. */
export const hole = (bed: number, k: number) => {
	const { x, z } = middle(bed);
	return { x: x + (k < EACH ? -1 : 1) * GARDEN.aside, z: z + ((k % EACH) - (EACH - 1) / 2) * GARDEN.apart };
};
/** Which bed a place on the ground is in, or null. */
export function bedAt(x: number, z: number): number | null {
	for (let bed = 0; bed < BEDS; bed++) {
		const m = middle(bed);
		if (Math.abs(x - m.x) < GARDEN.wide / 2 - 0.05 && Math.abs(z - m.z) < GARDEN.deep / 2 - 0.05) return bed;
	}
	return null;
}

/** How long a bed stays wet, in seconds; how much slower dry earth and drowned earth grow anything, and how much faster dug-in compost does. */
const DRIES = DAY * 0.75;
const POOR = 0.35;
const FED = 1.5;
/** How wet a plant is best, 0 to 1: under it is dry, over it drowns. */
export const DAMP = { low: 0.25, high: 0.86 };

/** What is in a hole: nothing, a plant, or where one was pulled whole or torn. */
export type Hole = 0 | 1 | 2 | 3;
/** One bed as a save keeps it. */
export interface Bed {
	/** How far each furrow is drawn, 0 to 1, and from which end. */
	furrows: [number, number];
	ends: [0 | 1, 0 | 1];
	crop: Crop | null;
	holes: Hole[];
	/** How wet it is by each plant, 0 to 1. */
	wet: number[];
	/** How far what is sown has grown, 0 to 1 when it is ripe. */
	grown: number;
	fed: boolean;
}
export const fallow = (): Bed => ({ furrows: [0, 0], ends: [0, 0], crop: null, holes: Array<Hole>(HOLES).fill(0), wet: Array<number>(HOLES).fill(0), grown: 0, fed: false });

export type State = 'fallow' | 'tilled' | 'growing' | 'ripe';
export const state = (b: Bed): State => (b.crop ? (b.grown >= 1 ? 'ripe' : 'growing') : b.furrows.every((f) => f >= 1) ? 'tilled' : 'fallow');
/** Which of its row's stages it is at. */
export const phase = (b: Bed): number => {
	const last = grows(b.crop!).stages.length - 1;
	return b.grown >= 1 ? last : Math.min(last - 1, Math.floor(b.grown * last));
};
const mean = (all: readonly number[]) => all.reduce((a, b) => a + b, 0) / all.length;
/** How fast it grows for its earth, next to as fast as its row says. */
export const pace = (b: Bed): number => mean(b.wet.map((w) => (w < DAMP.low || w > DAMP.high ? POOR : 1))) * (b.fed ? FED : 1);

/** Time goes by for a bed, wherever the player is. */
export function grow(b: Bed, dt: number): void {
	if (b.crop) b.grown = Math.min(1, b.grown + (dt * pace(b)) / (grows(b.crop).grow_days * DAY));
	for (let k = 0; k < HOLES; k++) b.wet[k] = Math.max(0, b.wet[k] - dt / DRIES);
}

const between = (v: unknown, least: number, most: number) => Math.max(least, Math.min(most, Number(v) || 0));
/** The beds out of a save, whatever is in it. */
export function kept(all: unknown): Bed[] {
	return Array.from({ length: BEDS }, (_, i) => {
		const was = (Array.isArray(all) ? all[i] : null) as Partial<Bed> | null;
		if (!was || typeof was !== 'object') return fallow();
		const two = <T>(of: (k: number) => T): [T, T] => [of(0), of(1)];
		return {
			furrows: two((k) => between(was.furrows?.[k], 0, 1)),
			ends: two((k): 0 | 1 => (was.ends?.[k] === 1 ? 1 : 0)),
			crop: CROPS.find((c) => c === was.crop) ?? null,
			holes: Array.from({ length: HOLES }, (_, k) => between(was.holes?.[k], 0, 3) as Hole),
			wet: Array.from({ length: HOLES }, (_, k) => between(was.wet?.[k], 0, 1)),
			grown: between(was.grown, 0, 1),
			fed: was.fed === true,
		};
	});
}

/** How far to either side of its line a furrow can be drawn and be straight, in metres. */
export const straight = (level: number): number => 0.055 + 0.05 * ease(action('farming', 'till-earth'), level);
/** How far ahead of what is drawn the hoe can bite, how fast it can go and still turn the earth, in furrows and in furrows a second, and how long after a fault the next counts, in seconds. */
const BITE = 0.16;
const FASTEST = 1.5;
const AGAIN = 0.7;

/** Drawing the hoe along a furrow: `u` is how far along it the blade is from the end begun at, `off` how far to its side in metres. */
export class Furrow {
	flaws = 0;
	/** How far to the side it is, for as long as it is in the earth. */
	off = 0;
	private waits = 0;

	constructor(public done: number, readonly width: number) {}

	/** Whether the hoe can be put in here to go on. */
	takes(u: number, off: number): boolean {
		return Math.abs(u - this.done) < BITE && Math.abs(off) < 0.2;
	}

	step(dt: number, u: number, off: number): 'draws' | 'crooked' | 'skips' | 'rests' {
		this.off = off;
		this.waits = Math.max(0, this.waits - dt);
		const bad = Math.abs(off) > this.width ? 'crooked' : u - this.done > Math.max(BITE, FASTEST * dt) ? 'skips' : null;
		if (bad) {
			if (this.waits) return 'rests';
			this.flaws++;
			this.waits = AGAIN;
			return bad;
		}
		if (u <= this.done) return 'rests';
		this.done = u > 0.96 ? 1 : Math.min(u, this.done + FASTEST * dt);
		return 'draws';
	}
}

/** The seed hand goes along both furrows by itself, and lets a seed go when told to: near enough to a hole it is sown, and between them it is lost. */
export class Sowing {
	/** How far along the holes the hand is, from half a hole before the first. */
	at = -0.7;
	flaws = 0;
	readonly sown: Hole[] = Array<Hole>(HOLES).fill(0);
	private readonly speed: number;
	readonly near: number;
	private readonly tried = new Set<number>();

	constructor(level: number) {
		const eased = ease(action('farming', 'sow-crop'), level);
		this.speed = 1.75 - 0.35 * eased;
		this.near = 0.24 + 0.1 * eased;
	}

	get finished(): boolean {
		return this.at > HOLES - 0.4;
	}

	/** Returns a hole that was gone past with nothing let go over it. */
	step(dt: number): number | null {
		const was = this.at;
		this.at += dt * this.speed;
		const past = Math.floor(this.at - this.near);
		if (past < 0 || past >= HOLES || past < was - this.near || this.tried.has(past)) return null;
		this.tried.add(past);
		this.flaws++;
		return past;
	}

	drop(): { k: number; sown: boolean } {
		const k = Math.max(0, Math.min(HOLES - 1, Math.round(this.at)));
		const sown = Math.abs(this.at - k) <= this.near && !this.sown[k];
		if (sown) {
			this.sown[k] = 1;
			this.tried.add(k);
		} else this.flaws++;
		return { k, sown };
	}
}

/** How fast water sinks in where it is poured, per second. */
const POURS = 0.62;
/** Pours by a plant. Says so as it begins to stand in water. */
export function pour(b: Bed, k: number, dt: number): 'soaks' | 'drowns' | 'full' {
	const was = b.wet[k];
	b.wet[k] = Math.min(1, was + POURS * dt);
	return was < DAMP.high && b.wet[k] >= DAMP.high ? 'drowns' : was >= 1 ? 'full' : 'soaks';
}

/** How hard a plant can be drawn at, as the look goes up, in radians a second: under it nothing gives, over it the root snaps. */
export function draws(level: number): { low: number; high: number } {
	const eased = ease(action('farming', 'reap-crop'), level);
	return { low: 0.12 - 0.04 * eased, high: 0.85 + 0.45 * eased };
}
/** How far the look goes up for a plant to come, in radians, and how quickly the pull is felt, per second. */
const COMES = 0.32;
const FEELS = 14;

/** Pulling one plant up. `rises` is how far the look went up since the last frame, in radians. */
export class Pull {
	done = 0;
	/** How hard it is drawn at. */
	force = 0;

	constructor(readonly band: { low: number; high: number }) {}

	step(dt: number, rises: number): 'comes' | 'snaps' | null {
		if (dt <= 0) return null;
		this.force += (Math.max(0, rises) / dt - this.force) * (1 - Math.exp(-dt * FEELS));
		if (this.force > this.band.high) return 'snaps';
		if (this.force >= this.band.low) this.done = Math.min(1, this.done + Math.max(0, rises) / COMES);
		return this.done >= 1 ? 'comes' : null;
	}
}

/** What a reaped bed comes to: what its row says a full one does, less for what is missing and half for what was torn. */
export function brings(b: Bed): { ref: Ref; count: number } {
	const { yield_per_tile, yield_ref } = grows(b.crop!);
	const share = b.holes.reduce<number>((sum, h) => sum + (h === 1 || h === 2 ? 1 : h === 3 ? 0.5 : 0), 0) / HOLES;
	return { ref: yield_ref as Ref, count: Math.max(1, Math.round(yield_per_tile * share)) };
}
export const farm = (ref: 'till-earth' | 'sow-crop' | 'reap-crop'): Action => action('farming', ref);
