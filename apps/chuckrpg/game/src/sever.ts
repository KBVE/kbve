import { BufferAttribute, BufferGeometry, CanvasTexture, DetachedBindMode, Matrix4, Object3D, Quaternion, Skeleton, SkinnedMesh, Vector3, type Bone } from 'three';
import { cutting, ends, suits, type Plan } from './cutting';
import { Loose, type Point } from './verlet';
import type { Look } from './looks';
import { sorts } from './sorts';
import type { Footing } from './walker';

export interface Cut {
	limb: string;
	bone: string;
	/** The bone it goes toward; or, for what has no bones of its own, the two ends of it in `bone`'s space and how wide of them it goes. */
	to: string;
	/** Comes away at the joint with all that goes with `bone`, and is not cut across. */
	whole?: boolean;
	part?: { from: [number, number, number]; tip: [number, number, number]; wide: number };
	/** Where between the two it is: past the folds, where nothing but the limb crosses the plane. */
	at: number;
	/** How far from square across the limb, in radians. */
	slant: number;
	/** The limb's half width there, in metres. */
	r: number;
}

const along = (limb: string, bone: string, to: string, ...places: [number, number, number][]): Cut[] => places.map(([at, slant, r]) => ({ limb, bone, to, at, slant, r }));
/** Each limb from the trunk out, and the bone its last one ends at. */
const CHAINS = ['l', 'r'].flatMap((s) => [
	{ limbs: [`upperarm_${s}`, `forearm_${s}`, `hand_${s}`], end: `middle_03_${s}` },
	{ limbs: [`thigh_${s}`, `shin_${s}`, `foot_${s}`], end: `ball_${s}` },
]);

/** Every place a body comes apart, each before those further out. Its index is its bit in what a foe has lost. */
export const CUTS: Cut[] = [
	...along('head', 'neck_01', 'head', [0.25, 0, 0.1]),
	...['l', 'r'].flatMap((s) => [
		...along(`upperarm_${s}`, `upperarm_${s}`, `lowerarm_${s}`, [0.3, 0, 0.05], [0.55, 0.45, 0.05], [0.8, -0.3, 0.045]),
		...along(`forearm_${s}`, `lowerarm_${s}`, `hand_${s}`, [0.1, 0, 0.04], [0.42, 0.4, 0.04], [0.75, 0.35, 0.03]),
		...along(`hand_${s}`, `hand_${s}`, `middle_03_${s}`, [0.1, 0, 0.03]),
		...along(`thigh_${s}`, `thigh_${s}`, `calf_${s}`, [0.3, 0, 0.08], [0.55, -0.35, 0.075], [0.8, 0.3, 0.065]),
		...along(`shin_${s}`, `calf_${s}`, `foot_${s}`, [0.1, 0, 0.055], [0.42, 0.45, 0.055], [0.75, -0.35, 0.04]),
		...along(`foot_${s}`, `foot_${s}`, `ball_${s}`, [0.3, 0, 0.04]),
	]),
];

/** How one sort of body comes apart. */
export class Seams {
	/** For each cut, the bits of itself and all further out. */
	readonly beyond: number[];

	/** `chains` are limbs that hang from one another, and the bone the last of each ends at. */
	constructor(
		readonly cuts: Cut[],
		private readonly chains: { limbs: string[]; end: string }[] = [],
	) {
		this.beyond = cuts.map(({ limb, at }) => {
			const out = chains.flatMap(({ limbs }) => (limbs.includes(limb) ? limbs.slice(limbs.indexOf(limb) + 1) : []));
			return cuts.reduce((bits, c, n) => bits | (out.includes(c.limb) || (c.limb === limb && c.at >= at) ? 1 << n : 0), 0);
		});
	}

	/** The bone its last one ends at, for a limb that others hang from or that hangs from one. */
	end(limb: string): string | undefined {
		return this.chains.find((c) => c.limbs.includes(limb))?.end;
	}

	/** Whether nothing of `limb` is left to hit. */
	lost(gone: number, limb: string): boolean {
		return has(gone, this.of(limb)[0]);
	}

	/** How much of `limb`'s length is left. */
	left(gone: number, limb: string): number {
		return this.cuts[this.of(limb).find((n) => has(gone, n)) ?? -1]?.at ?? 1;
	}

	of(limb: string): number[] {
		return this.cuts.flatMap((c, n) => (c.limb === limb ? [n] : []));
	}

	/** The cut nearest `at`, 0 to 1 along a limb, of those it still has. */
	at(limb: string, at: number, gone = 0): number {
		const there = this.of(limb).filter((n) => !has(gone, n));
		return there.reduce((best, n) => (Math.abs(this.cuts[n].at - at) < Math.abs(this.cuts[best].at - at) ? n : best), there[0] ?? -1);
	}

	without(gone: number, cut: number): number {
		return gone | this.beyond[cut];
	}
}

export const PEOPLE = new Seams(CUTS, CHAINS);
const of = (limb: string) => PEOPLE.of(limb);
/** Whether a cut is one of those lost. */
export const has = (gone: number, n: number | undefined) => n !== undefined && (gone & (1 << n)) !== 0;

/** `gone` with what is past `cut` gone too. */
export const without = (gone: number, cut: number): number => PEOPLE.without(gone, cut);
/** Whether nothing of `limb` is left to hit. */
export const lost = (gone: number, limb: string): boolean => PEOPLE.lost(gone, limb);
/** Whether the far end of `limb` is gone, though some of it may be left. */
export const short = (gone: number, limb: string): boolean => has(gone, of(limb).at(-1));
/** How much of `limb`'s length is left. */
export const left = (gone: number, limb: string): number => PEOPLE.left(gone, limb);
/** The cut nearest `at`, 0 to 1 along a limb, of those it still has. */
export const cutAt = (limb: string, at: number, gone = 0): number => PEOPLE.at(limb, at, gone);

export type Blow = 'holds' | 'limp' | 'off';

/** What `harm` does to a limb with `health` left: a full blow that ruins it takes it off, a lesser one leaves it hanging for the next. */
export function blow(limb: string, health: number, harm: number): Blow {
	if (harm < health) return 'holds';
	return of(limb).length && (health <= 0 || harm >= 1) ? 'off' : 'limp';
}

interface Corner {
	position: number[];
	normal: number[];
	uv: number[];
	/** Weight by bone. */
	skin: Map<number, number>;
	/** Its place on the sheet of a cloak; see `hang`. */
	drape?: number[];
}

function build(corners: Corner[], index?: number[]): BufferGeometry {
	const g = new BufferGeometry();
	for (const name of ['position', 'normal', 'uv'] as const) g.setAttribute(name, new BufferAttribute(Float32Array.from(corners.flatMap((c) => c[name])), name === 'uv' ? 2 : 3));
	const bones = new Uint16Array(corners.length * 4);
	const weights = new Float32Array(corners.length * 4);
	corners.forEach((c, i) => {
		const top = [...c.skin].sort((a, b) => b[1] - a[1]).slice(0, 4);
		const all = top.reduce((s, [, w]) => s + w, 0) || 1;
		top.forEach(([bone, w], k) => {
			bones[i * 4 + k] = bone;
			weights[i * 4 + k] = w / all;
		});
	});
	g.setAttribute('skinIndex', new BufferAttribute(bones, 4));
	g.setAttribute('skinWeight', new BufferAttribute(weights, 4));
	if (corners.length && corners.every((c) => c.drape)) g.setAttribute('aDrape', new BufferAttribute(Float32Array.from(corners.flatMap((c) => c.drape!)), 2));
	if (index) g.setIndex(index);
	return g;
}

/** A skin with a corner more for each of `edges`, `along` the way between the two it is between. */
function halved(g: BufferGeometry, edges: ArrayLike<number>, along: ArrayLike<number>): BufferGeometry {
	const out = new BufferGeometry();
	const { count } = g.getAttribute('position');
	const all = count + along.length;
	for (const name of ['position', 'normal', 'uv', 'aDrape']) {
		const a = g.getAttribute(name);
		if (!a) continue;
		const { itemSize } = a;
		const v = new Float32Array(all * itemSize);
		for (let i = 0; i < count; i++) for (let k = 0; k < itemSize; k++) v[i * itemSize + k] = a.getComponent(i, k);
		for (let e = 0; e < along.length; e++) {
			const [from, to] = [edges[e * 2] * itemSize, edges[e * 2 + 1] * itemSize];
			for (let k = 0; k < itemSize; k++) v[(count + e) * itemSize + k] = v[from + k] + (v[to + k] - v[from + k]) * along[e];
		}
		out.setAttribute(name, new BufferAttribute(v, itemSize));
	}
	const [from, much] = [g.getAttribute('skinIndex'), g.getAttribute('skinWeight')];
	const [bones, weights] = [new Uint16Array(all * 4), new Float32Array(all * 4)];
	const set = (i: number, skin: Map<number, number>) => {
		const top = [...skin].sort((a, b) => b[1] - a[1]).slice(0, 4);
		const sum = top.reduce((s, [, w]) => s + w, 0) || 1;
		top.forEach(([bone, w], k) => ([bones[i * 4 + k], weights[i * 4 + k]] = [bone, w / sum]));
	};
	for (let i = 0; i < count; i++) {
		let sum = 0;
		for (let k = 0; k < 4; k++) sum += weights[i * 4 + k] = Math.max(0, much.getComponent(i, k));
		for (let k = 0; k < 4; k++) if ((weights[i * 4 + k] /= sum || 1)) bones[i * 4 + k] = from.getComponent(i, k);
	}
	for (let e = 0; e < along.length; e++) {
		const skin = new Map<number, number>();
		for (const [i, share] of [[edges[e * 2], 1 - along[e]], [edges[e * 2 + 1], along[e]]])
			for (let k = i * 4; k < i * 4 + 4; k++) if (weights[k]) skin.set(bones[k], (skin.get(bones[k]) ?? 0) + weights[k] * share);
		set(count + e, skin);
	}
	out.setAttribute('skinIndex', new BufferAttribute(bones, 4));
	out.setAttribute('skinWeight', new BufferAttribute(weights, 4));
	return out;
}

/** A body's skin and, where it has been cut, the flesh inside. */
export interface Flayed {
	skin: BufferGeometry;
	flesh: BufferGeometry;
	/** Whether the skin is nobody else's. */
	own?: boolean;
}

/** Sorts the edges of a cut into those that join up: two bones cut side by side have an end each. */
function rings(rim: Corner[][]): Corner[][][] {
	const key = (c: Corner) => c.position.map((v) => Math.round(v * 1e5)).join();
	const of = new Map<string, Corner[][]>();
	for (const edge of rim) {
		const [a, b] = edge.map(key);
		const [one, other] = [of.get(a) ?? [], of.get(b) ?? []];
		const ring = one === other ? one : [...one, ...other];
		ring.push(edge);
		for (const k of [a, b]) of.set(k, ring);
		if (one !== other) for (const e of ring) for (const c of e) of.set(key(c), ring);
	}
	return [...new Set(of.values())];
}

/**
 * A body cut everywhere it can be once, so that losing a limb only picks which triangles are drawn.
 * Every foe shares it, and what one has lost is a number: the sum of its limbs' bits.
 */
export class Anatomy {
	private readonly base: BufferGeometry;
	private readonly triangles: readonly number[];
	/** The limbs each triangle goes with, as bits. */
	private readonly goes: readonly number[];
	/** The edges of each open cut, and the way out along the limb there. */
	private readonly rims: (Plan['rims'][number] | undefined)[];
	/** Each cut's open end, as triangles facing down the limb, once it was asked for. */
	private readonly ends: (Corner[] | undefined)[] = [];
	private readonly made = new Map<string, Flayed>();
	/** The corners of the triangles it was made from, three to each. */
	private readonly source: ArrayLike<number>;
	private readonly corners0: number;

	/** `plan` is how it comes apart, if that was worked out before for the same skin or one with its corners elsewhere; with `only`, it is of those triangles of that skin alone. */
	constructor(
		geometry: BufferGeometry,
		skeleton: Skeleton,
		readonly seams = PEOPLE,
		plan?: Plan,
		only?: ReadonlySet<number>,
	) {
		const known = plan && (only ? plan.corners === geometry.getAttribute('position').count : suits(plan, geometry));
		const { edges, along, triangles, goes, from, rims, corners } = known ? plan : cutting(geometry, skeleton, seams);
		const kept = known ? only : undefined;
		this.source = geometry.index?.array ?? Array.from({ length: corners }, (_, i) => i);
		this.corners0 = corners;
		this.base = halved(geometry, edges, along);
		const left = Array.from(goes, (_, t) => t).filter((t) => !kept || kept.has(from[t]));
		this.triangles = left.flatMap((t) => [triangles[t * 3], triangles[t * 3 + 1], triangles[t * 3 + 2]]);
		this.goes = left.map((t) => goes[t]);
		this.rims = seams.cuts.map((_, n) => rims.find((r) => r.cut === n)).map((r) => (r && kept ? { ...r, edges: r.edges.filter((_, i) => kept.has(r.edges[i - (i % 3) + 2])) } : r));
	}

	/** The same body, cut the same, with its corners where `move` has them. */
	reshaped(move: (base: BufferGeometry) => BufferAttribute): Anatomy {
		const base = new BufferGeometry();
		for (const [name, a] of Object.entries(this.base.attributes)) base.setAttribute(name, a);
		base.setAttribute('position', move(this.base));
		return Object.assign(Object.create(Anatomy.prototype) as Anatomy, this, { base, ends: [], made: new Map() });
	}

	/** One of its corners. */
	private corner(i: number): Corner {
		const { position, normal, uv, skinIndex, skinWeight, aDrape } = this.base.attributes;
		const read = (a: typeof position) => Array.from({ length: a.itemSize }, (_, k) => a.getComponent(i, k));
		const skin = new Map<number, number>();
		for (let k = 0; k < 4; k++) if (skinWeight.getComponent(i, k) > 0) skin.set(skinIndex.getComponent(i, k), skinWeight.getComponent(i, k));
		return { position: read(position), normal: read(normal), uv: read(uv), skin, drape: aDrape && read(aDrape) };
	}

	private open(n: number): Corner[] {
		const rim = this.rims[n];
		if (!rim) return [];
		const { limb, whole } = this.seams.cuts[n];
		const edges = Array.from({ length: rim.edges.length / 3 }, (_, e) => [this.corner(rim.edges[e * 3]), this.corner(rim.edges[e * 3 + 1])]);
		return rings(edges).flatMap((ring) => this.close(ring, new Vector3(...rim.way), insideOf(limb), whole));
	}

	/** Fills a cut with a fan round its middle, its picture laid out from the middle to the rim. */
	private close(rim: Corner[][], way: Vector3, inside: Inside, ragged = false): Corner[] {
		if (!rim.length) return [];
		const middle = new Vector3();
		const skin = new Map<number, number>();
		for (const c of rim.flat()) {
			middle.add(new Vector3(...c.position));
			for (const [bone, w] of c.skin) skin.set(bone, (skin.get(bone) ?? 0) + w);
		}
		middle.divideScalar(rim.length * 2);
		const normal = way.toArray();
		const across = new Vector3(Math.abs(way.x) < 0.9 ? 1 : 0, Math.abs(way.x) < 0.9 ? 0 : 1, 0).cross(way).normalize();
		const up = way.clone().cross(across);
		const heart: Corner = { position: middle.toArray(), normal, uv: on(inside, 0.5, 0.5), skin };
		return rim.flatMap((edge) => {
			const [a, b] = edge.map((c): Corner => {
				const out = new Vector3(...c.position).sub(middle);
				const [x, y] = [out.dot(across), out.dot(up)];
				const far = Math.hypot(x, y) || 1;
				return { ...c, normal, uv: on(inside, 0.5 + (x / far) * 0.5, 0.5 + (y / far) * 0.5) };
			});
			// A ragged rim already goes the right way round, and has edges along `way`.
			const facing = ragged || new Vector3(...a.position).sub(middle).cross(new Vector3(...b.position).sub(middle)).dot(way) > 0;
			return facing ? [heart, a, b] : [heart, b, a];
		});
	}

	/** The end at cut `n`, facing down the limb or, for the limb's own end, back up it. */
	private end(n: number, back: boolean): Corner[] {
		const e = (this.ends[n] ??= this.open(n));
		if (!back) return e;
		return e.map((_, i) => e[i - (i % 3) + [0, 2, 1][i % 3]]).map((c) => ({ ...c, normal: c.normal.map((v) => -v) }));
	}

	/** Of `gone`, those not further out than another of them. */
	private bare(gone: number): number[] {
		const { cuts, beyond } = this.seams;
		return cuts.map((_, n) => n).filter((n) => gone & (1 << n) && !cuts.some((_, k) => k !== n && gone & (1 << k) && beyond[k] & (1 << n)));
	}

	private make(key: string, keep: (goes: number) => boolean, ends: Corner[], shed?: ReadonlySet<number>): Flayed {
		let made = this.made.get(key);
		if (!made) {
			this.made.set(key, (made = { skin: this.cover(keep), flesh: build(ends) }));
		}
		return shed?.size ? { skin: this.cover(keep, shed), flesh: made.flesh, own: true } : made;
	}

	private cover(keep: (goes: number) => boolean, shed?: ReadonlySet<number>): BufferGeometry {
		const skin = new BufferGeometry();
		for (const [name, a] of Object.entries(this.base.attributes)) skin.setAttribute(name, a);
		const index: number[] = [];
		for (let t = 0; t < this.goes.length; t++) if (keep(this.goes[t]) && !shed?.has(t)) index.push(this.triangles[t * 3], this.triangles[t * 3 + 1], this.triangles[t * 3 + 2]);
		return skin.setIndex(index);
	}

	/** Every triangle's three corners, as they are numbered in any skin of it; `shed` is of these. */
	get corners(): readonly number[] {
		return this.triangles;
	}

	/** Its own triangles that lie where `hidden`, triangles of what it was made from, lay: the same ones, and those of them cut in two. */
	covering(hidden: ReadonlySet<number>): Set<number> {
		const key = (a: number, b: number, c: number) => [a, b, c].sort((x, y) => x - y).join();
		const whole = new Set<string>();
		const under = new Uint8Array(this.corners0);
		for (const t of hidden) {
			const [a, b, c] = [0, 1, 2].map((k) => this.source[t * 3 + k]);
			whole.add(key(a, b, c));
			under[a] = under[b] = under[c] = 1;
		}
		const out = new Set<number>();
		for (let t = 0; t < this.goes.length; t++) {
			const [a, b, c] = [0, 1, 2].map((k) => this.triangles[t * 3 + k]);
			const old = [a, b, c].filter((i) => i < this.corners0);
			if (whole.has(key(a, b, c)) || (old.length < 3 && old.length && old.every((i) => under[i]))) out.add(t);
		}
		return out;
	}

	/** Whether a triangle is on a body that has lost `gone`. */
	has(t: number, gone: number): boolean {
		return !(this.goes[t] & gone);
	}

	/** What is left of a body that has lost `gone`, and of its bare bones `shed`. */
	body(gone: number, shed?: ReadonlySet<number>): Flayed {
		return this.make(`${gone}`, (goes) => !(goes & gone), this.bare(gone).flatMap((n) => this.end(n, false)), shed);
	}

	/** What comes off at cut `n`, from a body that had already lost `gone`. */
	piece(n: number, gone: number, shed?: ReadonlySet<number>): Flayed {
		const lost = gone & this.seams.beyond[n] & ~(1 << n);
		return this.make(`${n} ${lost}`, (goes) => !!(goes & (1 << n)) && !(goes & lost), [...this.end(n, true), ...this.bare(lost).flatMap((k) => this.end(k, false))], shed);
	}
}

const PAGE = 64;
/** What a cut shows by where it is, in the order they lie side by side on a page: one bone, two, a neck's, or a tail's. */
const INSIDES = ['bone', 'pair', 'neck', 'tail'] as const;
export type Inside = (typeof INSIDES)[number];

export const insideOf = (limb: string): Inside => (/^head/.test(limb) ? 'neck' : /^(tail|whip)/.test(limb) ? 'tail' : /^(fore|hind|shin)/.test(limb) ? 'pair' : 'bone');

/** Where a place on one of them, 0 to 1 each way, is on the page: half a texel in, so that none runs into the next. */
function on(inside: Inside, u: number, v: number): [number, number] {
	return [(INSIDES.indexOf(inside) + (0.5 + u * (PAGE - 1)) / PAGE) / INSIDES.length, v];
}

type Colour = [number, number, number];
const [BONE, MARROW, GAP, PALE, HOLLOW]: Colour[] = [[196, 176, 142], [104, 26, 22], [58, 6, 6], [172, 148, 132], [26, 3, 5]];
/** A bone with its marrow, `r` across the half of it. */
const shaft = (far: number, r: number): Colour | null => (far < r * 0.42 ? MARROW : far < r ? BONE : far < r + 0.06 ? GAP : null);
/** A pipe with a wall about what is hollow. */
const pipe = (far: number, r: number, wall: Colour): Colour | null => (far < r * 0.62 ? HOLLOW : far < r ? wall : far < r + 0.04 ? GAP : null);

/** What of an inside other than muscle is at a place, from its middle and as shares of its half width: `x` toward the front of a neck, `y` to a side. */
export function organ(inside: Inside, x: number, y: number): Colour | null {
	const from = (a: number, b: number, wide = 1) => Math.hypot(x - a, (y - b) / wide);
	switch (inside) {
		// It lies to one side, as it does in an arm.
		case 'bone':
			return shaft(from(0.12, -0.1), 0.24);
		case 'pair':
			return shaft(from(-0.14, -0.24), 0.23) ?? shaft(from(0.14, 0.32), 0.16);
		case 'tail': {
			const wings = Math.min(Math.abs(x), Math.abs(y)) < 0.07 && Math.hypot(x, y) < 0.52;
			return from(-0.02, 0) < 0.08 ? PALE : from(0, 0) < 0.3 || wings ? BONE : from(0, 0) < 0.36 ? GAP : null;
		}
		case 'neck': {
			// The backbone with its cord behind, the gullet and the windpipe before it, and a great vessel to each side.
			const cord = from(-0.56, 0);
			if (cord < 0.09) return PALE;
			if (cord < 0.12) return HOLLOW;
			const wings = Math.abs(x + 0.44) < 0.06 && Math.abs(y) < 0.44;
			if (cord < 0.2 || from(-0.28, 0) < 0.21 || wings) return BONE;
			if (from(-0.28, 0) < 0.26 || cord < 0.25) return GAP;
			return pipe(from(0.46, 0), 0.2, PALE) ?? pipe(from(0.13, 0.04, 1.7), 0.1, [136, 58, 52]) ?? pipe(from(0.1, 0.44), 0.09, [128, 34, 32]) ?? pipe(from(0.1, -0.44), 0.09, [128, 34, 32]);
		}
	}
}

/** The insides of living limbs side by side: skin, fat, muscle, and what `organ` has in them. */
export function flesh(): CanvasTexture {
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [PAGE * INSIDES.length, PAGE];
	const g = canvas.getContext('2d')!;
	let seed = 5;
	const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	INSIDES.forEach((inside, n) => {
		// Bundles of muscle: each point belongs to the nearest, and is dark between two.
		const bundles = Array.from({ length: 22 }, () => [random() - 0.5, random() - 0.5, 0.7 + random() * 0.5]);
		for (let y = 0; y < PAGE; y++)
			for (let x = 0; x < PAGE; x++) {
				const [u, v] = [(x + 0.5) / PAGE - 0.5, (y + 0.5) / PAGE - 0.5];
				const r = Math.hypot(u, v) * 2 + (random() - 0.5) * 0.06;
				const [first, second] = bundles.map(([a, b, k]) => [Math.hypot(u - a, v - b), k]).sort((a, b) => a[0] - b[0]);
				const muscle = [122, 14, 14].map((c) => c * (second[0] - first[0] < 0.025 ? 0.5 : first[1]));
				const rgb = organ(inside, u * 2 + (random() - 0.5) * 0.03, v * 2 + (random() - 0.5) * 0.03) ?? (r < 0.9 ? muscle : r < 0.95 ? [150, 84, 56] : [84, 10, 10]);
				const k = 0.85 + random() * 0.3;
				g.fillStyle = `rgb(${rgb.map((c) => Math.min(255, c * k) | 0).join()})`;
				g.fillRect(n * PAGE + x, y, 1, 1);
			}
	});
	return new CanvasTexture(canvas);
}

/** The inside of an old bone, the same in every limb: a hard rim round dry honeycomb. */
export function marrow(): CanvasTexture {
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [PAGE * INSIDES.length, PAGE];
	const g = canvas.getContext('2d')!;
	let seed = 11;
	const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
	for (let n = 0; n < INSIDES.length; n++)
		for (let y = 0; y < PAGE; y += 2)
			for (let x = 0; x < PAGE; x += 2) {
				const r = Math.hypot((x + 1) / PAGE - 0.5, (y + 1) / PAGE - 0.5) * 2 + (random() - 0.5) * 0.08;
				const k = r > 0.66 ? 0.85 + random() * 0.2 : random() < 0.45 ? 0.16 : 0.4 + random() * 0.15;
				g.fillStyle = `rgb(${[198, 180, 142].map((c) => Math.min(255, c * k) | 0).join()})`;
				g.fillRect(n * PAGE + x, y, 2, 2);
			}
	return new CanvasTexture(canvas);
}

/** Lets go of a skin's own order of triangles, and not of the corners, which every other skin shares. */
function free(skin: BufferGeometry): void {
	for (const name of Object.keys(skin.attributes)) skin.deleteAttribute(name);
	skin.dispose();
}

/** How big each knob is that a piece rests on, in metres. */
const KNOB = 0.008;

/** How a piece is turned, by its ends and the two knobs across it. */
function facing([a, b, left, right]: Point[]): Quaternion {
	const x = b.at.clone().sub(a.at).normalize();
	const z = x.clone().cross(left.at.clone().sub(right.at)).normalize();
	return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, z.clone().cross(x), z));
}

/** A limb that has come off: the body's own skin, held in the pose it was cut in. */
/** Something worn over a body, which comes apart with it. */
export interface Worn {
	mesh: SkinnedMesh;
	anatomy: Anatomy;
}

export class Piece {
	readonly figure = new Object3D();
	readonly skin: SkinnedMesh;
	/** What it is of, and half its thickness at the cut. */
	readonly limb: string;
	readonly r: number;
	/** The way it leaves its cut end, and where its far end is from there, in the figure's own axes. */
	readonly stem: Vector3;
	private readonly far: Vector3;
	/** The way it bends from there, square to that. */
	readonly bend: Vector3;
	private readonly own: boolean;
	/** What it can rest on, from its cut end and in the figure's own axes: its two ends, then what sticks out furthest each way. */
	private readonly rest: Point[];
	private fall: Loose;
	private readonly way: Vector3;
	/** Where its cut end is while someone carries it. */
	carried: Vector3 | null = null;

	/** `body` is the mesh it comes off at cut `n`, posed and having lost `gone`; `throws` how fast its cut end and its far end fly. */
	constructor(body: SkinnedMesh, n: number, gone: number, { skin, flesh, own = false }: Flayed, inside: SkinnedMesh['material'], throws: [Vector3, Vector3], private readonly level: Footing, seams = PEOPLE, worn: Worn[] = []) {
		body.updateWorldMatrix(true, false);
		const { bones, boneInverses } = body.skeleton;
		const held = bones.map((b) => {
			const copy = new Object3D() as Bone;
			b.updateWorldMatrix(true, false);
			copy.matrixWorld.copy(b.matrixWorld);
			return copy;
		});
		// With nothing left to bind by, the skin comes out of its bones in the room's own axes, as it stood when cut.
		const skeleton = new Skeleton(held, boneInverses.map((m) => m.clone().multiply(body.bindMatrix)));
		const hold = (g: BufferGeometry, material: SkinnedMesh['material']) => {
			const mesh = sorts(new SkinnedMesh(g, material));
			mesh.bindMode = DetachedBindMode;
			mesh.bind(skeleton, new Matrix4());
			mesh.frustumCulled = false;
			mesh.matrixAutoUpdate = false;
			this.figure.add(mesh);
			return mesh;
		};
		const stands = (name: string) => held[bones.findIndex((b) => b.name === name)].matrixWorld;
		const at = (c: Cut) => {
			const [from, to] = ends(c, stands);
			return from.lerp(to, c.at);
		};
		const cut = seams.cuts[n];
		const a = at(cut);
		const to = ends(cut, stands)[1];
		[this.limb, this.r, this.stem] = [cut.limb, cut.r, to.clone().sub(a).normalize()];
		// It lies on its two ends: the cut, and the hand or foot or where that was cut off.
		const next = seams.cuts.find((_, k) => k !== n && has(gone & seams.beyond[n], k));
		const end = cut.part ? undefined : seams.end(cut.limb);
		const b = next ? at(next) : end ? new Vector3().setFromMatrixPosition(stands(end)) : to;
		if (!end && !cut.part) b.add(b.clone().sub(a));
		this.far = b.clone().sub(a);
		this.way = this.far.clone().normalize();
		this.bend = this.far.clone().addScaledVector(this.stem, -this.far.dot(this.stem));
		if (this.bend.length() < 0.01) this.bend.set(1, 0, 0).cross(this.stem).add(new Vector3(0, 0, 1e-3));
		this.bend.normalize();
		this.own = own;
		this.skin = hold(skin, body.material);
		const open = hold(flesh, inside);
		const over = worn.map((w) => hold(w.anatomy.piece(n, gone).skin, w.mesh.material));
		for (const mesh of [this.skin, open, ...over]) mesh.matrix.makeTranslation(-a.x, -a.y, -a.z);
		this.figure.position.copy(a);
		this.rest = this.knobs(a);
		this.fall = this.loose(throws);
	}

	private knobs(a: Vector3): Point[] {
		const rest = [new Vector3(), this.far.clone()].map((at) => ({ at, r: this.r }));
		const used = [...new Set(this.skin.geometry.index?.array ?? [])];
		if (used.length < 12) return rest;
		const side = this.way.clone().cross(this.bend).normalize();
		const over = side.clone().cross(this.way);
		const ways = [side, over, this.way].flatMap((w) => [w, w.clone().negate()]);
		const most = ways.map(() => ({ at: new Vector3(), far: -Infinity }));
		const p = new Vector3();
		for (let i = 0; i < used.length; i += Math.ceil(used.length / 500)) {
			this.skin.getVertexPosition(used[i], p).sub(a);
			ways.forEach((w, k) => {
				const far = p.dot(w);
				if (far <= most[k].far) return;
				most[k].far = far;
				most[k].at.copy(p);
			});
		}
		for (const end of rest) end.r = KNOB;
		return [...rest, ...most.map(({ at }) => ({ at, r: KNOB }))];
	}

	private loose([near, far]: [Vector3, Vector3]): Loose {
		const { position, quaternion } = this.figure;
		const points = this.rest.map(({ at, r }) => ({ at: at.clone().applyQuaternion(quaternion).add(position), r }));
		const sticks = points.flatMap((_, b) => points.slice(0, b).map((_, a) => ({ a, b })));
		const long = this.far.lengthSq();
		return new Loose(points, sticks, this.rest.map(({ at }) => near.clone().lerp(far, Math.min(1, Math.max(0, at.dot(this.far) / long)))), this.level);
	}

	/** Lets go of it where its figure is in the room, its cut end and its far end thrown so. */
	release(throws: [Vector3, Vector3]): void {
		this.way.copy(this.far).applyQuaternion(this.figure.quaternion).normalize();
		this.fall = this.loose(throws);
		this.carried = null;
	}

	/** Its two ends, wherever it lies. */
	get ends(): [Vector3, Vector3] {
		return [this.fall.points[0].at, this.fall.points[1].at];
	}

	/** Knocks it along, in metres a second. */
	push(way: Vector3): void {
		this.fall.push(way);
	}

	get still(): boolean {
		return this.fall.still;
	}

	/** Falls again if it lay on or against something in this box. */
	stir(lo: Vector3, hi: Vector3): void {
		const near = 0.2;
		if (this.fall.points.some(({ at }) => at.x > lo.x - near && at.x < hi.x + near && at.y > lo.y - near && at.y < hi.y + near && at.z > lo.z - near && at.z < hi.z + near)) this.fall.wake();
	}

	/** The way out of its cut end. */
	get out(): Vector3 {
		return this.way.clone().negate();
	}

	/** Where its cut end is, for what drips from it. */
	get end(): Vector3 {
		return this.carried ?? this.fall.points[0].at;
	}

	update(dt: number): void {
		if (this.carried || this.fall.still) return;
		this.fall.update(dt);
		const { points } = this.fall;
		const [a, b] = points;
		const way = b.at.clone().sub(a.at).normalize();
		this.figure.position.copy(a.at);
		if (points.length > 2) this.figure.quaternion.copy(facing(points)).multiply(facing(this.rest).invert());
		else this.figure.quaternion.premultiply(new Quaternion().setFromUnitVectors(this.way, way));
		this.way.copy(way);
	}

	/** The body's skin is shared; only the held pose is its own. */
	dispose(): void {
		if (this.own) free(this.skin.geometry);
		this.skin.skeleton.dispose();
		this.figure.removeFromParent();
	}
}

/** One foe's body as it stands: its skin less what it has lost, the flesh at each end, and the outline that throws its shadow. */
export class Remains {
	private readonly flesh: SkinnedMesh;
	private gone = 0;
	/** The triangles of the bones knocked out of it, and whether its skin is for that its own. */
	readonly shed = new Set<number>();
	private own = false;
	private worn: Worn[] = [];
	/** The triangles of its skin that what it wears covers. */
	private covered = new Set<number>();

	constructor(
		readonly body: SkinnedMesh,
		public anatomy: Anatomy,
		private readonly inside: SkinnedMesh['material'],
		private readonly ghost?: { mesh: SkinnedMesh; anatomy: Anatomy },
		/** Whose it is, by their hair. */
		readonly look?: Look,
	) {
		this.flesh = sorts(new SkinnedMesh(anatomy.body(0).flesh, inside));
		this.flesh.frustumCulled = false;
		body.parent!.add(this.flesh);
		this.flesh.bind(body.skeleton, body.bindMatrix);
		this.show(0);
	}

	get seams(): Seams {
		return this.anatomy.seams;
	}

	/** Takes triangles off it, which something else now draws. */
	lose(triangles: Iterable<number>): void {
		for (const t of triangles) this.shed.add(t);
		this.show(this.gone);
	}

	/** Puts on what is worn over it, in place of what was, and leaves out the skin it covers, as triangles of the skin it was made of. */
	dress(worn: Worn[], covers: ReadonlySet<number>): void {
		for (const w of this.worn) w.mesh.removeFromParent();
		this.worn = worn;
		this.covered = covers.size ? this.anatomy.covering(covers) : new Set();
		this.show(this.gone);
	}

	private get hidden(): ReadonlySet<number> {
		return this.covered.size ? new Set([...this.shed, ...this.covered]) : this.shed;
	}

	show(gone: number): void {
		const { skin, flesh, own = false } = this.anatomy.body(gone, this.hidden);
		for (const w of this.worn) w.mesh.geometry = w.anatomy.body(gone).skin;
		this.gone = gone;
		if (this.own) free(this.body.geometry);
		[this.body.geometry, this.own] = [skin, own];
		this.flesh.geometry = flesh;
		this.flesh.visible = gone !== 0;
		if (this.ghost) this.ghost.mesh.geometry = this.ghost.anatomy.body(gone).skin;
	}

	/** Whether what is past `cut` takes `other` with it. */
	beyond(cut: number, other: number): boolean {
		return has(this.seams.beyond[cut], other);
	}

	/** What throws its shadow, if that is a thing of its own. */
	get shadow(): SkinnedMesh | undefined {
		return this.ghost?.mesh;
	}

	/** Where `cut` is, and the way out along the limb. */
	end(cut: number): { at: Vector3; way: Vector3 } {
		const c = this.seams.cuts[cut];
		const { bones } = this.body.skeleton;
		const [a, b] = ends(c, (name) => {
			const bone = bones.find((x) => x.name === name)!;
			bone.updateWorldMatrix(true, false);
			return bone.matrixWorld;
		});
		const way = b.sub(a);
		return { at: a.addScaledVector(way, c.at), way: way.normalize() };
	}

	/** Takes what is past `cut` off a body that had lost `gone`, thrown at `fly`. */
	sever(cut: number, gone: number, fly: Vector3, level: Footing): Piece {
		// The far end goes faster, so it turns over as it flies.
		const piece = new Piece(this.body, cut, gone, this.anatomy.piece(cut, gone, this.hidden), this.inside, [fly.clone(), fly.clone().multiplyScalar(1.5).setY(fly.y + 0.8)], level, this.seams, this.worn);
		this.show(this.seams.without(gone, cut));
		return piece;
	}

	/** Its skin's triangles are every foe's, and its material stays, or the next foe's would be compiled again. */
	dispose(): void {
		if (this.own) free(this.body.geometry);
		this.body.skeleton.dispose();
		this.flesh.removeFromParent();
		this.ghost?.mesh.removeFromParent();
	}
}
