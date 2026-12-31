import { Vector3 } from 'three';
import type { Ink } from './gear';
import { chance } from './masonry';
import { across, axes, face, slant, top, type Pit, type Split } from './outcrop';
import { itemdb } from './rows';
import { action, type Action } from './skill';
import { OUTCROPS, height, type Ore, type Outcrop } from './valley';

/** What works a seam. */
export const PICKAXE = 'pickaxe';
/** What each pick is worth, the best first: how far a blow bites that rings, and how many wrong blows on a vein do it no harm. */
export const PICKS = { 'diamond-pickaxe': itemdb['diamond-pickaxe'].tool, 'crystal-pickaxe': itemdb['crystal-pickaxe'].tool, 'iron-pickaxe': itemdb['iron-pickaxe'].tool, 'bronze-pickaxe': itemdb['bronze-pickaxe'].tool, [PICKAXE]: itemdb[PICKAXE].tool };
export type Pick = keyof typeof PICKS;
/** The best of those there are. */
export const best = (has: (ref: Pick) => boolean): Pick | null => (Object.keys(PICKS) as Pick[]).find(has) ?? null;
/** Whatever a seam gives, worked or crumbled. */
export const MINED: ReadonlySet<string> = new Set(['stone', ...(['gather-coal', 'gather-copper-ore', 'gather-tin-ore', 'gather-iron-ore', 'gather-cobalt-ore', 'gather-adamantine-ore', 'gather-crystal-ore'] as const).flatMap((ore) => (action('mining', ore).outputs ?? []).map((o) => o.item_ref))]);

/** How an ore breaks: in square blocks, in lumps, or in crystals that come to a point. */
export type Form = 'block' | 'lump' | 'point';
/** What each ore is made of, what glitters in it, the tell of which crack is the seam, what it stains the rock about it, as light, and how much light of its own it has, if any. */
export const LOOKS: Record<Ore, { ink: Ink; bright: Ink; form: Form; stain: [number, number, number]; glow?: number }> = {
	'gather-coal': { ink: 'dark', bright: 'steel', form: 'block', stain: [0.035, 0.036, 0.042] },
	'gather-copper-ore': { ink: 'malachite', bright: 'crust', form: 'lump', stain: [0.1, 0.235, 0.17] },
	'gather-tin-ore': { ink: 'iron', bright: 'linen', form: 'point', stain: [0.62, 0.55, 0.42] },
	'gather-iron-ore': { ink: 'rust', bright: 'iron', form: 'lump', stain: [0.27, 0.125, 0.07] },
	'gather-cobalt-ore': { ink: 'cobalt', bright: 'azure', form: 'point', stain: [0.05, 0.1, 0.34], glow: 0.55 },
	'gather-adamantine-ore': { ink: 'adamant', bright: 'violet', form: 'block', stain: [0.09, 0.035, 0.15], glow: 0.35 },
	'gather-crystal-ore': { ink: 'crystal', bright: 'diamond', form: 'point', stain: [0.32, 0.46, 0.52], glow: 0.5 },
};

export interface Vein extends Outcrop {
	/** The ground under it, at its lowest. */
	foot: number;
	salt: number;
}

export const VEINS: readonly Vein[] = OUTCROPS.map((o, i) => {
	const [c, n] = [Math.cos(o.yaw), Math.sin(o.yaw)];
	// One in a wall stands on the ground before its face, as what is under its back is well up the slope.
	const corners = [-1, 0, 1].flatMap((a) => (o.walled ? [1, 1.25] : [-1, 1]).map((b) => height(o.x + (a * o.w * c + b * o.d * n) / 2, o.z + (-a * o.w * n + b * o.d * c) / 2)));
	return { ...o, foot: Math.min(...corners), salt: i * 13 + 5 };
});

/** What a vein goes by in a save and online: where it is, so that it is still the same one when more are found. */
export const named = (v: Vein) => `${Math.round(v.x)},${Math.round(v.z)}`;
/** How long each vein has left as rubble, in seconds, as a save keeps it: only those that are. */
export const spent = (rubble: readonly number[]): Record<string, number> => Object.fromEntries(VEINS.flatMap((v, i) => (rubble[i] > 0 ? [[named(v), Math.ceil(rubble[i])]] : [])));
/** The same out of a save, none longer than `most`. */
export const respent = (kept: Record<string, number> | undefined, most: number): number[] => VEINS.map((v) => Math.max(0, Math.min(most, Number(kept?.[named(v)]) || 0)));

/** How far to either side of a face's even slope a look is followed to find the rock, and in what steps, in metres. */
const WALK = 0.45;
const PACE = 0.03;

/** Where on a face, of those `open`, a look from `eye` along `look` lands within `reach` of the eye stooped as far as `stoop`, in its own terms. */
export function aimed(eye: Vector3, look: Vector3, veins: readonly Vein[], reach: number, open: (i: number) => boolean, stoop = 0): { i: number; u: number; h: number } | null {
	let best: { i: number; u: number; h: number } | null = null;
	let nearest = reach + stoop;
	veins.forEach((v, i) => {
		if (Math.hypot(v.x - eye.x, v.z - eye.z) > reach + stoop + v.w) return;
		if (!open(i) || Math.hypot(v.x - eye.x, v.z - eye.z) > reach + v.w) return;
		const { right, out } = axes(v);
		const facing = look.dot(slant(v));
		if (facing > -0.15) return;
		const [at, on] = [new Vector3(), new Vector3()];
		let [u, h] = [0, 0];
		/** How far before the rock a look has come after so many metres. */
		const before = (far: number) => {
			at.copy(eye).addScaledVector(look, far);
			const x = (at.x - v.x) * right.x + (at.z - v.z) * right.z;
			h = at.y - v.foot;
			u = across(v, Math.max(-v.w / 2, Math.min(v.w / 2, x)), Math.max(0, Math.min(v.high, h)));
			return at.dot(out) - face(v, u, Math.max(0, Math.min(v.high, h)), 0, on).dot(out);
		};
		let far = Math.max(0, face(v, 0, v.high / 2).sub(eye).dot(slant(v)) / facing - WALK);
		const last = Math.min(nearest, far + 2 * WALK);
		while (far < last && (before(far) > 0 || Math.abs(u) >= v.w / 2 || h >= top(v, u))) far += PACE;
		if (far >= last) return;
		let [lo, hi] = [Math.max(0, far - PACE), far];
		for (let k = 0; k < 6; k++) {
			far = (lo + hi) / 2;
			if (before(far) > 0) lo = far;
			else hi = far;
		}
		before(hi);
		if (at.distanceTo(eye.clone().setY(Math.max(at.y, eye.y - stoop))) > reach) return;
		if (Math.abs(u) >= v.w / 2 || h <= 0 || h >= top(v, u)) return;
		nearest = far;
		best = { i, u, h };
	});
	return best;
}

/** The cracks on a face: the seam, struck along in order, and the false cracks that branch off it. In metres across and up. */
export interface Seam {
	path: [u: number, h: number][];
	forks: { from: number; to: [u: number, h: number] }[];
}

/** The most places a seam is struck at: any more would lie too near each other to be told apart. */
const MOST = 7;
/** How many blows a seam takes: one more than the seconds the row gives its work. */
export const blows = (a: Action): number => Math.min(MOST, Math.round((a.duration_ms ?? 3000) / 1000) + 1);

/** How many false cracks a seam shows someone at `level`: the most at the level the ore needs, none once they have outgrown it. */
export function decoys(a: Action, level: number): number {
	const top = a.outgrown_level ?? a.required_level + 20;
	return Math.max(0, Math.min(3, Math.round(3 * (1 - (level - a.required_level) / Math.max(1, top - a.required_level)))));
}

/** How brightly the next place to strike glints for someone at `level`, 0 to 1: not at all to a beginner at the ore. */
export function glints(a: Action, level: number): number {
	const top = a.outgrown_level ?? a.required_level + 20;
	return Math.max(0, Math.min(1, (level - a.required_level - 2) / Math.max(1, (top - a.required_level) * 0.6)));
}

/** How near the place to be struck a blow has to land on the face, in metres. */
export const NEAR = 0.09;
/** How far apart any two places to strike are, so that one is never taken for another. */
const APART = 0.17;

/** How long a seam is at the most, and how high up its rock it goes, in metres: what is worked without a step to the side, or a reach. */
const LONG = 1.01;
const TALLEST = 1.12;

/** A seam across a vein, with `forks` false cracks; `salt` makes each a new one. */
export function seam(v: Vein, strikes: number, forks: number, salt: number): Seam {
	const roll = (k: number) => chance(v.salt, salt, 400 + k);
	const way = roll(0) < 0.5 ? -1 : 1;
	const [lo, hi] = [v.high * 0.2 + (v.walled ? 0.25 : 0), Math.min(TALLEST, v.high * 0.78)];
	const long = Math.min(LONG, v.w * 0.72);
	const step = long / Math.max(1, strikes - 1);
	const path: Seam['path'] = [];
	let h = lo + (hi - lo) * (0.25 + 0.5 * roll(1));
	for (let k = 0; k < strikes; k++) {
		if (k) h = Math.min(hi, Math.max(lo, h + (roll(k + 2) - 0.5) * 0.3));
		path.push([way * (k * step - long / 2), h]);
	}
	const all = [...path];
	const out: Seam['forks'] = [];
	for (let k = 0, tries = 0; out.length < forks && tries < 40; tries++, k = (k + 1) % Math.max(1, strikes - 1)) {
		const [u, h0] = path[k];
		const off = (roll(50 + tries) < 0.5 ? -1 : 1) * (0.18 + 0.12 * roll(60 + tries));
		const to: [number, number] = [u + way * step * (0.7 + 0.3 * roll(70 + tries)), h0 + off];
		if (to[1] < lo * 0.7 || to[1] > hi * 1.05 || Math.abs(to[0]) > long * 0.583 || out.some((f) => f.from === k)) continue;
		if (all.some(([a, b]) => Math.hypot(a - to[0], b - to[1]) < APART)) continue;
		out.push({ from: k, to });
		all.push(to);
	}
	return { path, forks: out };
}

/** How many wrong blows a vein takes before it falls to rubble. */
export const HOLD = 3;

/** How many blows each place along a seam takes before its ore comes free: more for harder ore. */
export const deep = (a: Action): number => Math.min(5, 3 + Math.floor(a.required_level / 10));

/** When a bitten place rings, in seconds since the pick was ready again. A blow then goes in twice as far. */
const RINGS = { from: 0.18, to: 0.5 };
/** Whether it rings `t` seconds on. */
export const rings = (t: number): boolean => t >= RINGS.from && t <= RINGS.to;
/** How brightly a bitten place glints `t` seconds on, 0 to 1: all of it only while it rings. */
export const ringing = (t: number): number => (rings(t) ? 1 : 0.4 * Math.max(0, t < RINGS.from ? t / RINGS.from : 1 - (t - RINGS.to) * 1.2));

const cleft = (from: [number, number], to: [number, number], wide: number, deep: number): Pit => ({ u: from[0], h: from[1], to, wide, deep });

/** What a blow did: freed the ore at its place, bit further into it, landed where the ore is already out, or glanced off the rock. */
export type Blow = 'frees' | 'bites' | 'spent' | 'glances';

/** A seam being worked: how far along it the blows have got, how far into the place it is at, how many more wrong ones it will bear, and where those landed. */
export class Working {
	done = 0;
	bit = 0;
	hold = HOLD;
	scars: [u: number, h: number][] = [];
	/** What the last blow did. */
	last: Blow | null = null;

	constructor(
		readonly seam: Seam,
		readonly deep = 1,
	) {}

	/** Where the next blow should land. */
	get next(): [number, number] | null {
		return this.seam.path[this.done] ?? null;
	}

	get finished(): boolean {
		return this.done >= this.seam.path.length;
	}

	get crumbled(): boolean {
		return this.hold <= 0;
	}

	/** Worked out without one blow wide. */
	get spotless(): boolean {
		return this.finished && !this.scars.length;
	}

	/** What the blows have hollowed out of the face. */
	get pits(): Pit[] {
		const { path } = this.seam;
		const all: Pit[] = this.scars.map(([u, h]) => ({ u, h, wide: 0.05, deep: 0.018 }));
		for (let k = 0; k < this.done; k++) all.push({ u: path[k][0], h: path[k][1], wide: 0.105, deep: 0.085 }, ...(k ? [cleft(path[k - 1], path[k], 0.04, 0.022)] : []));
		if (this.bit && this.next) all.push({ u: this.next[0], h: this.next[1], wide: 0.05 + 0.04 * (this.bit / this.deep), deep: 0.045 * (this.bit / this.deep) });
		if (this.finished) for (let k = 1; k < path.length; k++) all.push(cleft(path[k - 1], path[k], this.spotless ? 0.12 : 0.08, this.spotless ? 0.16 : 0.07));
		return all;
	}

	/** Where the rock has come apart, once the seam is worked out: further if no blow went wide. */
	get split(): Split | null {
		if (!this.finished) return null;
		const { path } = this.seam;
		return { path, far: this.spotless ? 0.13 : 0.08, way: path[0][0] < path[path.length - 1][0] ? 1 : -1 };
	}

	/** Whether a blow there would be into the false gold at the end of a false crack. */
	fooled(u: number, h: number): boolean {
		return this.seam.forks.some(({ to }) => Math.hypot(to[0] - u, to[1] - h) <= NEAR);
	}

	/** A blow at `u`, `h`, which only bites where the seam opens next, and further if the place `rang`. */
	strike(u: number, h: number, rang = false, pick: Pick = PICKAXE): Blow {
		return (this.last = this.lands(u, h, rang, PICKS[pick]));
	}

	private lands(u: number, h: number, rang: boolean, pick: (typeof PICKS)[Pick]): Blow {
		const next = this.next;
		if (!next || this.crumbled) return 'glances';
		if (Math.hypot(next[0] - u, next[1] - h) <= NEAR) {
			this.bit += rang && this.bit ? pick.bite : 1;
			if (this.bit < this.deep) return 'bites';
			this.bit = 0;
			this.done++;
			return 'frees';
		}
		if (this.seam.path.some(([a, b], k) => k < this.done && Math.hypot(a - u, b - h) <= NEAR)) return 'spent';
		if (this.scars.length >= pick.spares) this.hold--;
		this.bit = 0;
		this.scars.push([u, h]);
		return 'glances';
	}

	/** The place being bitten into closes again, left too long. */
	closes(): void {
		this.bit = 0;
	}
}

/** What a right blow frees: the row's ore, one more by the chance the level above the ore's gives, and each of its finds by its chance. */
export function frees(a: Action, level: number, roll: () => number): { ref: string; count: number }[] {
	const [ore, ...finds] = a.outputs ?? [];
	if (!ore) return [];
	const spare = roll() < (a.spare_per_level ?? 0) * Math.max(0, level - a.required_level) ? 1 : 0;
	return [{ ref: ore.item_ref, count: ore.quantity + spare }, ...finds.filter((f) => roll() < (f.chance ?? 1)).map((f) => ({ ref: f.item_ref, count: f.quantity }))];
}

/** What is in the heart of the rock, once it splits along a seam worked without one blow wide: two of the ore, and each find at four times its chance. */
export function heart(a: Action, roll: () => number): { ref: string; count: number }[] {
	const [ore, ...finds] = a.outputs ?? [];
	if (!ore) return [];
	return [{ ref: ore.item_ref, count: ore.quantity * 2 }, ...finds.filter((f) => roll() < 4 * (f.chance ?? 1)).map((f) => ({ ref: f.item_ref, count: f.quantity }))];
}

/** How much wear a blow takes of the pick: three times as much for one that glances off the rock, less as the level goes over the ore's. */
export function dents(a: Action, level: number, right: boolean): number {
	return (right ? 1 : 3) * Math.max(0.25, 1 - (a.care_per_level ?? 0) * Math.max(0, level - a.required_level));
}
