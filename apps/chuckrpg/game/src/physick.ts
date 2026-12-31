import { ease, type Gauge } from './craft';
import type { Action } from './skill';
import { HOLD, lasts, type Asks, type Work } from './work';

export type Shade = readonly [r: number, g: number, b: number];

/** What each potion is the colour of when it is done, 0 to 1 each. */
export const DRAUGHTS: Record<string, Shade> = {
	potion: [0.78, 0.1, 0.16],
	'vitality-potion': [0.88, 0.4, 0.12],
	antidote: [0.42, 0.62, 0.16],
	'mana-potion': [0.14, 0.32, 0.88],
	'rage-draught': [0.72, 0.36, 0.14],
	'iron-skin-potion': [0.44, 0.48, 0.54],
	elixir: [0.7, 0.94, 0.9],
};
/** What a brew goes through before that, each far from the next, and what it turns to if it is left. */
const THROUGH: readonly Shade[] = [[0.84, 0.76, 0.24], [0.2, 0.58, 0.5], [0.56, 0.24, 0.62], [0.8, 0.52, 0.56]];
const WATER: Shade = [0.84, 0.9, 0.82];
const MUD: Shade = [0.16, 0.11, 0.07];
/** How far past its shade a brew is when it has turned to mud. */
export const TURNED = 1.4;

const blend = (a: Shade, b: Shade, t: number): Shade => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const apart = (a: Shade, b: Shade) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** The shades a brew is to be brought to, one for each thing that goes in after the first, and its own last. */
export function shades(a: Action): Shade[] {
	const last = DRAUGHTS[a.outputs?.[0]?.item_ref ?? ''] ?? DRAUGHTS.potion;
	const free = THROUGH.filter((s) => apart(s, last) > 0.35);
	return [...Array.from({ length: Math.max(0, (a.inputs?.length ?? 1) - 1) }, (_, k) => free[(k + a.required_level) % free.length]), last];
}

/** How fine what is ground is to be, 0 to 1, and how long that takes a novice, in seconds. */
const FINE = 0.74;
const POUNDS = 1.7;
/** How quickly a boil comes and goes, per second, and how much of it is left off the flame. */
const BOILS = 2.6;
const STILL = 0.05;

export type Brew = 'ground' | 'coarse' | 'dust' | 'adds' | 'early' | 'late' | 'turns' | 'lifts';

/** A potion: what goes in is ground, and then the brew is brought from shade to shade, the next thing going in as each matches the book. */
export class Brewing implements Work<Brew> {
	/** How fine the first of it is, 0 to 1; it is in the flask once it is `ground`. */
	fine = 0;
	ground = false;
	/** Which shade the brew is on its way to, how far there it is, 1 being it, whether it is over the flame, and how hard it boils, 0 to 1. */
	at = 0;
	x = 0;
	lit = true;
	boil = 0;
	flaws = 0;
	readonly shades: Shade[];
	private from: Shade = WATER;
	private grinding = false;
	private t = 0;
	private readonly own: number;
	private readonly each: number;
	private readonly near: number;
	private readonly band: { low: number; high: number };

	constructor(a: Action, level: number, roll: () => number = Math.random) {
		this.shades = shades(a);
		this.each = Math.max(1.8, (lasts(a, level) * 1.6) / this.shades.length);
		this.near = 0.13 + 0.06 * ease(a, level);
		const half = 0.1 + 0.05 * ease(a, level);
		this.band = { low: FINE - half, high: FINE + half };
		this.own = roll() * 40;
	}

	get finished(): boolean {
		return !this.lost && this.at >= this.shades.length;
	}

	get lost(): boolean {
		return this.flaws >= HOLD;
	}

	/** Only the grinding has marks to go by: a brew is told by eye. */
	get gauge(): Gauge | null {
		return this.ground ? null : { heat: this.fine, band: this.band, done: 0, flaws: this.flaws, shades: ['#8a8a62', '#b8c070', '#e8e4c8'] };
	}

	/** What the brew looks like, and what the book says it is to be brought to. */
	get shade(): Shade {
		const to = this.wants;
		return this.x <= 1 ? blend(this.from, to, this.x) : blend(to, MUD, Math.min(1, (this.x - 1) / (TURNED - 1)));
	}

	get wants(): Shade {
		return this.shades[Math.min(this.at, this.shades.length - 1)];
	}

	step(dt: number, asks: Asks): Brew | null {
		if (this.finished || this.lost) return null;
		return this.ground ? this.brews(dt, asks) : this.grinds(dt, asks);
	}

	private grinds(dt: number, { holds }: Asks): Brew | null {
		const was = this.grinding;
		this.grinding = holds;
		if (holds) this.fine = Math.min(1, this.fine + dt / POUNDS);
		if (this.fine >= 1) {
			this.flaws++;
			this.ground = true;
			return 'dust';
		}
		if (holds || !was) return null;
		if (this.fine < this.band.low) return 'coarse';
		this.ground = true;
		if (this.fine <= this.band.high) return 'ground';
		this.flaws++;
		return 'dust';
	}

	private brews(dt: number, { strikes, turns }: Asks): Brew | null {
		this.t += dt;
		const t = this.t + this.own;
		if (turns) this.lit = !this.lit;
		// A boil comes on in surges, so that how long it has been says little.
		const to = this.lit ? 0.55 + 0.45 * Math.sin(t * 2.3) * Math.sin(t * 0.9 + 2) : STILL;
		this.boil += (to - this.boil) * (1 - Math.exp(-dt * BOILS));
		this.x += (dt * this.boil * 1.8) / this.each;
		if (this.x >= TURNED) {
			[this.x, this.from] = [0.3, WATER];
			this.flaws++;
			return 'turns';
		}
		if (!strikes) return turns ? 'lifts' : null;
		const off = this.x - 1;
		[this.from, this.x] = [this.shade, 0];
		this.at++;
		if (Math.abs(off) <= this.near) return 'adds';
		this.flaws++;
		return off < 0 ? 'early' : 'late';
	}
}
