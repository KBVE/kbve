import { ease } from './craft';
import { Work, long } from './hide';
import type { Ref } from './pack';
import { action, type Action, type Done, type Skill } from './skill';
import { life } from './wear';

type Roll = () => number;

/** The ways worn things are made good, and whose work each is. */
export const MENDS = { whet: ['smithing', 'whet-blade'], planish: ['smithing', 'beat-out-dents'], sew: ['leatherworking', 'sew-tears'], darn: ['tailoring', 'darn-cloth'], dress: ['carpentry', 'dress-wood'] } as const satisfies Record<string, readonly [Skill, string]>;
export type Mend = keyof typeof MENDS;
export const mending = (how: Mend): Action => action(MENDS[how][0], MENDS[how][1] as Done);

const WAYS: readonly (readonly [RegExp, Mend])[] = [
	[/-(staff|bow|wand)$|^(wooden-shield|buckler|round-shield|fishing-rod)$/, 'dress'],
	[/-sword$|pickaxe$|^(felling-axe|hoe)$/, 'whet'],
	[/^(leather|ranger)-|^pack$/, 'sew'],
	[/-(jacket|trousers|dress|cloak|cape)$|^bycocket$/, 'darn'],
	[/^(vanguard|blackened|verdant|chain|iron|bronze|crystal|kite|gold)-/, 'planish'],
];
/** How a thing is made good, or null for what never wears. */
export const mendOf = (ref: string): Mend | null => (life(ref) ? (WAYS.find(([of]) => of.test(ref))?.[1] ?? null) : null);

/** How much of the wear is left by work with so many flaws, 0 to 1. */
const LEFT = 0.2;
export const mended = (wear: number, flaws: number): number => Math.floor(wear * LEFT * flaws);
/** Whether there is enough wear on it to be worth the work. */
export const worth = (ref: Ref, wear: number): boolean => mendOf(ref) !== null && wear >= life(ref) * 0.05;

/** How many places along an edge are ground, how fast a stone that turns well takes one down, how fast steel on it heats and what is off it cools, a second. */
export const EDGE = 8;
const GRINDS = 1.7;
const HEATS = 0.95;
const COOLS = 0.5;
/** How much a push at the treadle adds to the stone's turning, how fast that runs down, a second, and how fast is fast enough and too fast. */
const TREADS = 0.2;
const RUNS_DOWN = 0.16;
const TURNS = { low: 0.42, high: 0.86 };

export type Ground = 'idle' | 'slow' | 'grinds' | 'burns' | 'skids';

/** A blade on a grindstone: the stone is kept turning, and the edge drawn along it so that no place of it stays on long enough to burn. */
export class Whetting extends Work {
	/** How fast the stone turns, 0 to 1. */
	spin = 0.3;
	/** How much each place still has to come down, 0 to 1, and how hot it is: at 1 it burns. */
	readonly dull: number[];
	readonly hot: number[] = Array(EDGE).fill(0);
	readonly band: { low: number; high: number };
	private readonly quick: number;
	private readonly heats: number;
	private lifted = false;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		const easy = ease(a, level);
		this.band = { low: TURNS.low - 0.06 * easy, high: TURNS.high + 0.08 * easy };
		this.dull = Array.from({ length: EDGE }, () => 0.55 + 0.45 * roll());
		this.quick = GRINDS / (long(a, level) / 6);
		this.heats = HEATS * (1 - 0.25 * easy);
	}

	get done(): number {
		return 1 - this.dull.reduce((n, d) => n + d, 0) / EDGE;
	}

	get finished(): boolean {
		return !this.spoiled && this.dull.every((d) => d <= 0);
	}

	tread(): void {
		this.spin = Math.min(1, this.spin + TREADS);
	}

	/** `at` is where along the edge the stone is, 0 to 1, or null off it. */
	step(dt: number, at: number | null, holds: boolean): Ground {
		this.spin = Math.max(0, this.spin - RUNS_DOWN * dt);
		const on = holds && at !== null && !this.lifted ? Math.max(0, Math.min(EDGE - 1, Math.floor(at * EDGE))) : -1;
		this.hot.forEach((h, k) => (this.hot[k] = Math.max(0, h - (k === on ? 0 : COOLS * dt))));
		if (!holds) this.lifted = false;
		if (on < 0 || this.finished || this.spoiled) return 'idle';
		if (this.spin > this.band.high) return this.flaw('skids');
		this.hot[on] += this.heats * dt * (this.dull[on] > 0 ? 1 : 1.6);
		if (this.hot[on] >= 1) {
			this.hot[on] = 0.4;
			return this.flaw('burns');
		}
		if (this.spin < this.band.low) return 'slow';
		this.dull[on] = Math.max(0, this.dull[on] - this.quick * dt);
		return 'grinds';
	}

	private flaw(how: 'skids' | 'burns'): Ground {
		this.flaws++;
		this.lifted = true;
		if (how === 'skids') this.spin = this.band.high - 0.2;
		return how;
	}
}

/** How deep a dent can be, how hard a blow has to be for one of a depth, 0 to 1, and how far beside that it still takes it out. */
export const DEEP = 3;
const FORCE = [0.3, 0.56, 0.82];
const NEAR = { least: 0.1, more: 0.05 };
/** How fast the hammer comes up while the button is held, a second, and how near a dent it has to fall, as a share of the plate. */
const LIFTS = 0.85;
const FALLS = 0.2;

export interface Dent {
	x: number;
	y: number;
	/** How deep it is, 0 for one that is out. */
	deep: number;
}
export type Blow = 'takes' | 'light' | 'hard' | 'beside';

/** A plate over a stake: the deeper a dent the harder the blow that takes it out, and a blow too hard makes another. */
export class Planishing extends Work {
	readonly dents: Dent[];
	/** How far up the hammer is, 0 to 1. */
	lift = 0;
	readonly near: number;
	private readonly all: number;
	private readonly roll: Roll;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.near = NEAR.least + NEAR.more * ease(a, level);
		// Spread over the plate, none on another.
		this.dents = Array.from({ length: 6 }, (_, k) => ({ x: ((k % 3) - 1) * 0.6 + (roll() - 0.5) * 0.24, y: (k < 3 ? 0.42 : -0.42) + (roll() - 0.5) * 0.3, deep: 1 + Math.floor(roll() * DEEP) }));
		this.all = this.dents.length;
	}

	get done(): number {
		return Math.max(0, 1 - this.dents.filter((d) => d.deep).length / this.all);
	}

	/** How hard a blow a dent wants, 0 to 1. */
	static wants(deep: number): number {
		return FORCE[Math.max(1, Math.min(DEEP, deep)) - 1];
	}

	/** The dent a place of the plate is on, -1 to 1 each way. */
	under(x: number, y: number): Dent | null {
		const far = (d: Dent) => Math.hypot(d.x - x, d.y - y);
		return this.dents.filter((d) => d.deep && far(d) < FALLS).sort((a, b) => far(a) - far(b))[0] ?? null;
	}

	raise(dt: number): void {
		this.lift = Math.min(1, this.lift + LIFTS * dt);
	}

	/** Lets the hammer fall at a place of the plate, -1 to 1 each way. */
	fall(x: number, y: number): Blow {
		const force = this.lift;
		this.lift = 0;
		const dent = this.under(x, y);
		if (!dent) {
			if (force < 0.12) return 'light';
			this.flaws++;
			return 'beside';
		}
		const by = force - Planishing.wants(dent.deep);
		if (by < -this.near) return 'light';
		if (by <= this.near) {
			dent.deep = 0;
			return 'takes';
		}
		// It goes through to the other side: what was a dent is one still.
		this.flaws++;
		dent.deep = 1 + Math.floor(this.roll() * DEEP);
		return 'hard';
	}
}
