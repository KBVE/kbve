import { ease, type Gauge } from './craft';
import type { Action } from './skill';
import { HOLD, lasts, type Asks, type Work } from './work';

/** How each is cooked: turned on a spit or in a pan, hung in smoke, stewed, baked, milled, or only packed together. */
export type Way = 'spit' | 'pan' | 'smoke' | 'pot' | 'oven' | 'quern' | 'packs';
const WAYS: Record<string, Way> = { 'fry-egg': 'pan', 'cook-perch': 'pan', 'fry-truffled-eggs': 'pan', 'smoke-salmon': 'smoke', 'simmer-stew': 'pot', 'simmer-forest-soup': 'pot', 'bake-bread': 'oven', 'bake-honey-cake': 'oven', 'bake-berry-tart': 'oven', 'mill-flour': 'quern' };
export const wayOf = (a: Action): Way => WAYS[a.ref] ?? (a.facility_refs?.length ? 'spit' : 'packs');

/** How brown is best, 0 raw to 1 burnt, and how far to either side of that is still golden. */
export const GOLDEN = 0.62;
const golden = (a: Action, level: number) => {
	const half = 0.12 + 0.05 * ease(a, level);
	return { low: GOLDEN - half, high: GOLDEN + half };
};
const BROWNS = ['#d8a08c', '#c07a2c', '#2a1a12'] as const;

/** How many sides each has that are browned one at a time. A cut of meat is turned by quarters. */
export const sidesOf = (a: Action): number => (a.ref === 'roast-meat' ? 4 : 2);
/** How quickly food held back from the fire browns, beside food held down to it, and what is not turned to it. */
const BACK = 0.3;
const ASIDE = 0.06;
/** How much more a fire gives as it flares, and how quickly the hand brings food down to it and up, per second. */
const FLARES = 0.45;
const MOVES = 6;

export type Roast = 'turns' | 'chars';

/** Food over the fire: each side is to be golden, and none is to stay there for longer. */
export class Roasting implements Work<Roast> {
	/** How brown each side is, and which is to the fire. */
	readonly sides: number[];
	at = 0;
	/** How near the fire it is held, 0 to 1, and how high that burns now. */
	near = 0;
	flare = 1;
	readonly band: { low: number; high: number };
	private readonly charred = new Set<number>();
	private readonly each: number;
	private readonly own: number;
	private t = 0;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		this.sides = Array.from({ length: sidesOf(a) }, () => 0);
		this.band = golden(a, level);
		this.each = Math.max(1.3, lasts(a, level) * 0.7);
		this.own = roll() * 40;
	}

	get finished(): boolean {
		return !this.lost && this.sides.every((s) => s >= this.band.low);
	}

	get lost(): boolean {
		return this.sides.some((s) => s >= 1);
	}

	get flaws(): number {
		return this.charred.size;
	}

	get gauge(): Gauge {
		return { heat: this.sides[this.at], band: this.band, done: this.sides.filter((s) => s >= this.band.low).length / this.sides.length, flaws: this.flaws, shades: BROWNS };
	}

	step(dt: number, { holds, turns }: Asks): Roast | null {
		this.t += dt;
		const [t, n] = [this.t + this.own, this.sides.length];
		this.flare = 1 + FLARES * Math.max(0, Math.sin(t * 1.9) * Math.sin(t * 0.83 + 1));
		this.near += ((holds ? 1 : 0) - this.near) * (1 - Math.exp(-dt * MOVES));
		if (turns) this.at = (this.at + 1) % n;
		const heat = (dt / this.each) * GOLDEN * (BACK + (1 - BACK) * this.near) * this.flare;
		let chars = false;
		this.sides.forEach((s, k) => {
			this.sides[k] = Math.min(1, s + heat * (k === this.at ? 1 : ASIDE));
			if (this.sides[k] <= this.band.high || this.charred.has(k)) return;
			this.charred.add(k);
			chars = true;
		});
		return chars ? 'chars' : turns ? 'turns' : null;
	}
}

export type Smoke = 'dries';

/** A fish hung in smoke that drifts, and has to be kept in it. */
export class Smoking implements Work<Smoke> {
	/** Where the smoke is, and the fish, each 0 to 1 across the fire. */
	smoke = 0.5;
	fish = 0.5;
	flaws = 0;
	done = 0;
	private readonly half: number;
	private readonly long: number;
	private readonly own: number;
	private t = 0;
	/** How long it has been out of the smoke, in seconds. */
	private out = -1.2;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		this.half = 0.1 + 0.05 * ease(a, level);
		this.long = lasts(a, level);
		this.own = roll() * 40;
	}

	get finished(): boolean {
		return this.done >= 1;
	}

	get lost(): boolean {
		return this.flaws >= HOLD;
	}

	get gauge(): Gauge {
		return { heat: this.fish, band: { low: this.smoke - this.half, high: this.smoke + this.half }, done: this.done, flaws: this.flaws, shades: ['#c98a78', '#8e5a34', '#c98a78'] };
	}

	step(dt: number, { across }: Asks): Smoke | null {
		this.t += dt;
		const t = this.t + this.own;
		this.smoke = 0.5 + 0.2 * Math.sin(t * 0.9) + 0.14 * Math.sin(t * 1.7 + 2);
		this.fish = Math.max(0, Math.min(1, across));
		if (Math.abs(this.fish - this.smoke) <= this.half) {
			this.done = Math.min(1, this.done + dt / this.long);
			this.out = Math.min(this.out, 0);
			return null;
		}
		this.out += dt;
		if (this.out < 0.6) return null;
		this.out = -0.6;
		this.flaws++;
		return 'dries';
	}
}

/** How much longer than the softest each takes to soften, as a share of the hardest. */
const HARD: Record<string, number> = { meat: 1, porcini: 0.95, carrot: 0.6, greens: 0.25, herb: 0.2 };
export const hard = (ref: string): number => HARD[ref] ?? 0.6;
/** How soft is tender, and how soft is mush in a novice's pot. */
const TENDER = 0.85;
const MUSH = 1.12;
/** The end of the gauge, in softness, and how long a pot stands before it catches, in seconds. */
const FULL = 1.4;
const CATCHES = 2.8;

export type Stew = 'drops' | 'stirs' | 'mush' | 'catches';

/** A pot: what is hardest goes in first, so that all of it is tender at once, and it is stirred or it catches. */
export class Stewing implements Work<Stew> {
	readonly parts: { ref: string; soft: number; in: boolean; mush: boolean }[];
	flaws = 0;
	/** How near it is to catching, 0 to 1. */
	stuck = 0;
	private readonly long: number;
	private readonly mush: number;

	constructor(a: Action, level: number) {
		this.parts = (a.inputs ?? []).map(({ item_ref }) => ({ ref: item_ref, soft: 0, in: false, mush: false }));
		this.long = lasts(a, level) * 2;
		this.mush = MUSH + 0.13 * ease(a, level);
	}

	get finished(): boolean {
		return !this.lost && this.parts.every((p) => p.soft >= TENDER);
	}

	get lost(): boolean {
		return this.flaws >= HOLD;
	}

	get gauge(): Gauge {
		const slow = this.parts.reduce((a, b) => (hard(b.ref) > hard(a.ref) ? b : a));
		return { heat: Math.min(1, slow.soft / FULL), band: { low: TENDER / FULL, high: this.mush / FULL }, done: this.parts.filter((p) => p.in).length / this.parts.length, flaws: this.flaws, shades: ['#a8584a', '#9a6a3a', '#4a3020'] };
	}

	step(dt: number, { answers, strikes }: Asks): Stew | null {
		const next = answers === null ? undefined : this.parts[answers - 1];
		const drops = !!next && !next.in;
		if (drops) next.in = true;
		if (strikes) this.stuck = 0;
		if (!this.parts.some((p) => p.in)) return null;
		let beat: Stew | null = drops ? 'drops' : strikes ? 'stirs' : null;
		for (const p of this.parts) {
			if (!p.in) continue;
			p.soft += dt / (this.long * hard(p.ref));
			if (p.soft <= this.mush || p.mush) continue;
			p.mush = true;
			this.flaws++;
			beat = 'mush';
		}
		this.stuck += dt / CATCHES;
		if (this.stuck < 1) return beat;
		this.stuck = 0;
		this.flaws++;
		return 'catches';
	}
}

/** How quickly the stone turns before it has been pushed well, and at most, in turns a second. */
const TURNS = { first: 0.75, most: 1.25, gains: 0.09, slows: 0.12 };

export type Mill = 'grinds' | 'jolts';

/** A quern: its handle is pushed on each time it comes by. */
export class Milling implements Work<Mill> {
	/** Where the handle is, 0 to 1 round. */
	turn = 0;
	rate = TURNS.first;
	flaws = 0;
	private good = 0;
	private pushed = false;
	private readonly many: number;
	readonly band: { low: number; high: number };

	constructor(a: Action, level: number) {
		this.many = Math.max(4, Math.round(lasts(a, level) * 2));
		const half = 0.1 + 0.04 * ease(a, level);
		this.band = { low: 0.75 - half, high: 0.75 + half };
	}

	get finished(): boolean {
		return this.good >= this.many;
	}

	get lost(): boolean {
		return this.flaws >= HOLD;
	}

	get gauge(): Gauge {
		return { heat: this.turn, band: this.band, done: this.good / this.many, flaws: this.flaws, shades: ['#8a8274', '#e8dcc0', '#8a8274'] };
	}

	step(dt: number, { strikes }: Asks): Mill | null {
		this.turn += this.rate * dt;
		if (this.turn >= 1) {
			this.turn -= 1;
			if (!this.pushed) this.rate = Math.max(TURNS.first, this.rate - TURNS.slows);
			this.pushed = false;
		}
		if (!strikes || this.pushed) return null;
		if (this.turn < this.band.low || this.turn > this.band.high) {
			this.rate = TURNS.first;
			this.flaws++;
			return 'jolts';
		}
		this.pushed = true;
		this.good++;
		this.rate = Math.min(TURNS.most, this.rate + TURNS.gains);
		return 'grinds';
	}
}

/** How much slower the side of a loaf that is turned from the fire browns. */
const FAR = 0.4;

export type Bake = 'turns' | 'pale' | 'chars';

/** A loaf by the fire, told by its crust alone: no two fires are as hot. */
export class Baking implements Work<Bake> {
	/** How brown the two ends of it are, and which is to the fire. */
	readonly sides = [0, 0];
	at = 0;
	flaws = 0;
	private drawn = false;
	private readonly band: { low: number; high: number };
	private readonly rate: number;

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		this.band = golden(a, level);
		this.rate = ((2 * GOLDEN) / (1 + FAR) / (lasts(a, level) * 1.8)) * (0.75 + 0.6 * roll());
	}

	readonly gauge = null;

	get finished(): boolean {
		return this.drawn && !this.lost;
	}

	get lost(): boolean {
		return this.sides.some((s) => s >= 1);
	}

	step(dt: number, { strikes, turns }: Asks): Bake | null {
		if (turns) this.at = 1 - this.at;
		this.sides.forEach((s, k) => (this.sides[k] = Math.min(1, s + dt * this.rate * (k === this.at ? 1 : FAR))));
		if (this.lost) return 'chars';
		if (!strikes) return turns ? 'turns' : null;
		if (this.sides.some((s) => s < this.band.low)) {
			this.flaws++;
			return 'pale';
		}
		this.flaws += this.sides.filter((s) => s > this.band.high).length;
		this.drawn = true;
		return null;
	}
}

/** How often a pack is pressed down before it is shut. */
const PRESSES = 3;

/** So much of one thing pressed into one. */
export class Packing implements Work<'presses'> {
	private n = 0;
	readonly flaws = 0;
	readonly lost = false;
	readonly gauge = null;

	get finished(): boolean {
		return this.n >= PRESSES;
	}

	/** How far down it is pressed, 0 to 1. */
	get done(): number {
		return this.n / PRESSES;
	}

	step(_: number, { strikes }: Asks): 'presses' | null {
		if (strikes) this.n++;
		return strikes ? 'presses' : null;
	}
}

export type Cooking = Roasting | Smoking | Stewing | Milling | Baking | Packing;
export function cooks(a: Action, level: number): Cooking {
	const way = wayOf(a);
	if (way === 'smoke') return new Smoking(a, level);
	if (way === 'pot') return new Stewing(a, level);
	if (way === 'quern') return new Milling(a, level);
	if (way === 'oven') return new Baking(a, level);
	return way === 'packs' ? new Packing() : new Roasting(a, level);
}
