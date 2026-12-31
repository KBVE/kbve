import { mapdb } from './rows';
import { action, type Action } from './skill';
import { Matrix4, Vector3 } from 'three';
import { KINDS } from './tree';
import type { Tree } from './valley';

/** What fells a tree. */
export const FELLS = 'felling-axe';
/** How high over a tree's foot it is cut, in metres. */
export const CUT = 0.82;
/** How far from the heart of the cut the lip of it is before the first stroke, and how much further off for each chip that is out, in metres. */
const LIP = { first: 0.05, each: 0.045 };
/** How far off its place a stroke may land for a beginner, and how much further for a master, in metres. */
const NEAR = { least: 0.045, more: 0.03 };
/** Where the back cut goes over the heart of the notch, in metres, so that a strip of wood is left for the tree to turn on. */
export const BACK = 0.05;
/** How often a tree cut from behind rocks, in times a second, and how far out it must be for the cut to be open to a beginner, of all the way, which a master need not wait for. */
const ROCKS = 0.7;
const OPENS = 0.35;
/** How far to the side each flaw turns its fall, and the most they do, in radians. */
const TWISTS = { each: 0.3, most: 1.3 };
/** How long a stump and a picked bush take to be whole again, in seconds, which they never are with the player by. */
export const GROWS = 1200;

/** What becomes of a stroke: a chip comes out, the axe sticks for want of a cut from the other side, it lands wide, goes too deep, cuts on from behind, is pinched as the tree leans back on it, or brings the tree down. */
export type Stroke = 'chips' | 'sticks' | 'wide' | 'deep' | 'cuts' | 'pinched' | 'falls';
export type Side = 'face' | 'back' | 'aside';

/** What a tree goes by in a save: where it stands. */
export const named = ({ x, z }: { x: number; z: number }) => `${x.toFixed(1)},${z.toFixed(1)}`;

/** What others are to know of what is cut: how long each tree, by `named`, and each bough, by that and `#` and which it is, has to grow yet; what has brought those that are coming down from where they stood; and the trees struck since that was last asked. */
export const felled = { gone: new Map<string, number>() as ReadonlyMap<string, number>, moves: new Map<string, Matrix4>(), struck: new Set<string>() };
/** A felled tree that has not all been made into logs, as a save keeps it: which way it fell and which way its notch was, in radians, how far over it is, how many logs it is and how many of those are cut, and its flaws. */
export interface Lain {
	way: number;
	face: number;
	flat: number;
	many: number;
	cut: number;
	flaws: number;
}
export const lain = (kept: Record<string, Lain> | undefined, gone: ReadonlyMap<string, unknown>): Map<string, Lain> =>
	new Map(Object.entries(kept ?? {}).filter(([k, v]) => gone.has(k) && v && [v.way, v.face, v.flat, v.many, v.cut, v.flaws].every(Number.isFinite) && v.many > 0 && v.cut < v.many));
/** From where the first log is cut to where the last ends, the ends of all of them. */
export const ends = (low: number, top: number, many: number): number[] => Array.from({ length: many }, (_, i) => low + ((top - low) * (i + 1)) / many);
/** What turns a tree over by `at` about the wood it was left to turn on. */
export function over(hinge: Vector3, way: Vector3, at: number): Matrix4 {
	return new Matrix4().makeTranslation(hinge).multiply(new Matrix4().makeRotationAxis(new Vector3(0, 1, 0).cross(way).normalize(), at)).multiply(new Matrix4().makeTranslation(hinge.clone().negate()));
}

/** Which boughs of a tree are among what is cut. */
export const offs = (cut: Iterable<string>, name: string): number[] => [...cut].flatMap((k) => (k.startsWith(`${name}#`) ? [Number(k.slice(name.length + 1))] : []));

/** Which of woodcutting's rows felling a tree is: an upright one is an elm, unless it is an ash. */
export const felling = ({ kind }: Pick<Tree, 'kind'>): Action => action('woodcutting', KINDS[kind].ash ? 'fell-ash' : KINDS[kind].build === 'upright' ? 'fell-elm' : 'gather-log');
const WHOLE = { 'fell-elm': mapdb['elm-tree'].harvest_yield, 'fell-ash': mapdb['ash-tree'].harvest_yield, 'gather-log': mapdb['oak-tree'].harvest_yield } as Record<string, number>;
/** How many strokes from above, and as many from below, open the notch of a trunk `r` metres wide from its middle, and how many from behind bring it down. */
export const strokes = (a: Action, r: number): number => Math.max(2, Math.min(4, Math.round(((a.duration_ms ?? 2500) / 1000) * (0.5 + r))));
/** How many logs come of it: what the tree's row gives for a thick one, and one fewer for each flaw. */
export const logs = (a: Action, r: number, flaws: number): number => Math.max(1, Math.round(WHOLE[a.ref] * Math.min(1, 0.35 + r)) - flaws);

/** A tree as it is being felled: a notch on the side it is to fall to, opened from above and below by turns, and then the cut behind it. */
export class Felling {
	/** How many chips are out from above, and from below, and how many strokes are in from behind. */
	high = 0;
	low = 0;
	back = 0;
	/** How long it has rocked, in seconds, and how many strokes went wrong. */
	private t = 0;
	flaws = 0;
	/** Where the axe bit wide: which way round the trunk from the notch, in radians, and how far over the heart of it. */
	readonly scars: [round: number, h: number][] = [];

	constructor(
		readonly wants: number,
		/** How easy it has become, 0 to 1. */
		readonly easy = 0,
	) {}

	get notched(): boolean {
		return this.high >= this.wants && this.low >= this.wants;
	}
	get down(): boolean {
		return this.back >= this.wants;
	}
	get spotless(): boolean {
		return this.down && !this.flaws;
	}

	/** How far from the heart of the cut the lip of the notch is, above or below, in metres. */
	lip(above: boolean): number {
		return LIP.first + LIP.each * (above ? this.high : this.low);
	}
	get near(): number {
		return NEAR.least + NEAR.more * this.easy;
	}

	/** How far the tree is rocked out over the notch, -1 to 1. It does not until it is cut from behind. */
	get rocks(): number {
		return this.back ? Math.sin(this.t * ROCKS * Math.PI * 2) : 0;
	}
	/** From how far out the cut behind it is open for the axe. */
	get opens(): number {
		return OPENS * (1 - this.easy);
	}
	rock(dt: number): void {
		if (this.back && !this.down) this.t += dt;
	}

	/** A stroke at `h` metres over the heart of the cut, `round` radians round the trunk from the notch. */
	strike(side: Side, h: number, round = 0): Stroke {
		const flaw = (s: Stroke): Stroke => {
			this.flaws++;
			return s;
		};
		const wide = (): Stroke => {
			this.scars.push([round, h]);
			return flaw('wide');
		};
		if (side === 'aside') return wide();
		if (side === 'face') {
			if (this.notched) return flaw('deep');
			const above = h > 0;
			if (Math.abs(Math.abs(h) - this.lip(above)) > this.near) return wide();
			// A chip is only cut loose from both sides.
			if ((above ? this.high - this.low : this.low - this.high) > 0) return flaw('sticks');
			if (above) this.high++;
			else this.low++;
			return 'chips';
		}
		if (!this.notched || Math.abs(h - BACK) > this.near) return wide();
		if (this.back && this.rocks < this.opens) return flaw('pinched');
		this.back++;
		return this.down ? 'falls' : 'cuts';
	}

	/** How far to the side of its notch it falls, in radians, to the side that `way`, -1 or 1, is. */
	twists(way: number): number {
		return Math.min(TWISTS.most, this.flaws * TWISTS.each) * way;
	}
}

/** Which side of a tree that is to fall along `fx`, `fz` someone stands on who is `x`, `z` from its middle. */
export function sided(fx: number, fz: number, x: number, z: number): Side {
	const by = (x * fx + z * fz) / Math.max(1e-6, Math.hypot(x, z));
	return by > 0.5 ? 'face' : by < -0.35 ? 'back' : 'aside';
}

/** How a tree comes down: `at` is how far over it is, in radians, and `pace` how fast it goes. Returns it a moment later, landed once it is `flat`. */
export function topples(at: number, pace: number, flat: number, dt: number): { at: number; pace: number; landed: boolean } {
	// A tree some ten metres high turning about its foot.
	const faster = pace + 1.5 * (9.8 / 10) * Math.sin(Math.max(0.05, at)) * dt;
	const to = at + faster * dt;
	return to >= flat ? { at: flat, pace: -faster * 0.12, landed: true } : { at: to, pace: faster, landed: false };
}

/** How far a twig is bent: it gives more the further it goes. */
export const bends = (bent: number, dt: number): number => bent + (0.45 + bent * 0.9) * dt;
/** The bend at which a twig snaps clean, for someone at so much `easy`. */
export const SNAPS = { low: 0.62, high: 0.8 };
export const snaps = (easy: number): { low: number; high: number } => ({ low: SNAPS.low - 0.06 * easy, high: SNAPS.high + 0.06 * easy });
/** What comes of a twig let go at a bend: it springs back and leaves its leaves in the hand, snaps clean, or tears to shreds. */
export const picked = (bent: number, { low, high }: { low: number; high: number }): 'springs' | 'snaps' | 'tears' => (bent < low ? 'springs' : bent <= high ? 'snaps' : 'tears');
/** How many twigs a bush has within reach. */
export const TWIGS: number = mapdb.sapling.harvest_yield;

/** What is cut or picked and how long it has yet to grow, in seconds, as a save keeps it. */
export const grown = (kept: Record<string, number> | undefined): Map<string, number> => new Map(Object.entries(kept ?? {}).flatMap(([k, v]): [string, number][] => (Number(v) > 0 ? [[k, Math.min(GROWS, Number(v))]] : [])));
export const growing = (all: ReadonlyMap<string, number>): Record<string, number> => Object.fromEntries([...all].filter(([, v]) => v > 0).map(([k, v]) => [k, Math.ceil(v)]));
