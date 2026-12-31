import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { chance } from './masonry';
import { TILES, Tile } from './room';
import { span } from './valley';
import type { Vein } from './vein';

/** How far a side leans in over its height, how far the front bulges, and how round the corners are, in metres. */
const LEAN = 0.16;
const BULGE = 0.05;
const ROUND = 0.32;
/** How far below the ground the rock goes, so none is seen to float. */
const sinks = (v: Vein) => (v.walled ? 0.6 : 0.12);
/** How far the front's fine cells go to either side, and how wide a cell is there and round the back. */
const FRONT = 0.6;
const CELL = 0.04;
const COARSE = 0.12;
const ROWS = 30;
const CAP = 5;
/** How big the flats the rock breaks into are, and how soft the edges between them, in metres. */
const FLAT = 0.27;
const EDGE = 0.012;
/** How many flat sides each rock is hewn to, how much of it each leaves, and the least of its width that is left anywhere. */
const HEWN = 7;
const LEAVES = [0.74, 0.9] as const;
/** How much more a boulder has lost of each, coming down. */
const WORN = 0.09;
const LEAST = 0.45;
/** How far over its shoulders a rock's peak stands, and how wide the peak is, as shares of its height and of the way round. */
const PEAK = 0.22;
const BROAD = 0.55;
/** How low rock that has fallen to rubble stands, as a share of its height. */
const FALLEN = 0.6;

/** A hollow struck into the face at `u`, `h`, or a cleft to `to`. */
export interface Pit {
	u: number;
	h: number;
	to?: [u: number, h: number];
	wide: number;
	deep: number;
}

/** Where a rock came apart: along `path` across its face, the part over it slid `far` to one side, in metres. */
export interface Split {
	path: readonly (readonly [u: number, h: number])[];
	far: number;
	way: 1 | -1;
}

/** How high a split is at `u`, level beyond its ends. */
function parts(path: Split['path'], u: number): number {
	const on = path[0][0] <= path[path.length - 1][0] ? path : [...path].reverse();
	if (u <= on[0][0]) return on[0][1];
	for (let k = 1; k < on.length; k++) {
		const [[a, p], [b, q]] = [on[k - 1], on[k]];
		if (u <= b) return p + ((q - p) * (u - a)) / (b - a);
	}
	return on[on.length - 1][1];
}

/** Across a vein, out of its face, and up. */
export function axes(v: Vein): { right: Vector3; out: Vector3; up: Vector3 } {
	const [c, n] = [Math.cos(v.yaw), Math.sin(v.yaw)];
	return { right: new Vector3(c, 0, -n), out: new Vector3(n, 0, c), up: new Vector3(0, 1, 0) };
}

/** The way a face looks, leaning back. */
export const slant = (v: Vein): Vector3 => {
	const { out, up } = axes(v);
	return out.multiplyScalar(v.high).addScaledVector(up, LEAN).normalize();
};

/** Half the way round a rock, from the middle of its front to the middle of its back. */
const half = (v: Vein) => v.w - 2 * ROUND + Math.PI * ROUND + v.d - 2 * ROUND;

/** Where `u` round a rock is on its outline, in its own terms, and the way out of it there. */
function ring(v: Vein, u: number): [x: number, z: number, nx: number, nz: number] {
	const side = u < 0 ? -1 : 1;
	const [a, b, arc] = [v.w / 2 - ROUND, v.d / 2 - ROUND, (Math.PI * ROUND) / 2];
	let s = Math.abs(u);
	if (s <= a) return [u, v.d / 2, 0, 1];
	s -= a;
	if (s <= arc) return [side * (a + ROUND * Math.sin(s / ROUND)), b + ROUND * Math.cos(s / ROUND), side * Math.sin(s / ROUND), Math.cos(s / ROUND)];
	s -= arc;
	if (s <= 2 * b) return [side * (v.w / 2), b - s, side, 0];
	s -= 2 * b;
	if (s <= arc) return [side * (a + ROUND * Math.cos(s / ROUND)), -b - ROUND * Math.sin(s / ROUND), side * Math.cos(s / ROUND), -Math.sin(s / ROUND)];
	return [side * Math.max(0, a - (s - arc)), -v.d / 2, 0, -1];
}

/** Where round a rock its peak is, as a share of half the way round. */
const summit = (v: Vein) => (chance(v.salt, 1, 610) - 0.5) * 0.7;

/** How high the rock stands at `u` round it. */
export function top(v: Vein, u: number): number {
	const T = half(v);
	const evens = Math.min(1, (T - Math.abs(u)) / 0.3);
	const off = Math.abs(u / T - summit(v));
	const peak = Math.max(0, 1 - Math.min(off, 2 - off) / BROAD);
	return v.high * (0.93 + PEAK * peak + evens * (0.025 * Math.sin(u * 5 + v.salt) + 0.02 * Math.sin(u * 13 + v.salt * 2)));
}

/** The flat sides each rock is hewn to: the way each faces, and how far out it is. None is cut across the front, which is worked. */
const sides = new Map<number, readonly (readonly [x: number, y: number, z: number, off: number])[]>();
function hewn(v: Vein) {
	let all = sides.get(v.salt);
	if (!all) {
		all = Array.from({ length: HEWN }, (_, k) => {
			const roll = (n: number) => chance(v.salt, k, 620 + n);
			// From one side of the front round the back to the other.
			const way = 0.75 + ((k + 0.2 + 0.6 * roll(0)) / HEWN) * (2 * Math.PI - 1.5);
			const tilt = v.fallen ? 0.25 + 0.3 * roll(1) : 0.1 + 0.6 * roll(1);
			const [x, y, z] = [Math.sin(way) * Math.cos(tilt), Math.sin(tilt), Math.cos(way) * Math.cos(tilt)];
			const reach = (Math.abs(x) * v.w + Math.abs(z) * v.d) / 2 + y * v.high;
			return [x, y, z, reach * (LEAVES[0] + (LEAVES[1] - LEAVES[0]) * roll(2) - (v.fallen ? WORN : 0))] as const;
		});
		sides.set(v.salt, all);
	}
	return all;
}

/** How much of its way out from the middle a place on the rock keeps, so as to lie within every flat side. */
function kept(v: Vein, x: number, h: number, z: number): number {
	let least = 1;
	for (const [nx, ny, nz, off] of hewn(v)) {
		const out = nx * x + nz * z;
		if (out > 1e-3) least = Math.min(least, (off - ny * h) / out);
	}
	return Math.max(LEAST, least);
}

/** The flats of every rock: where the middle of each is, how far it stands out, and how it tilts, across and up. */
const flats = new Map<string, readonly [u: number, h: number, lies: number, across: number, up: number]>();
function flat(v: Vein, i: number, j: number) {
	const key = `${v.salt},${i},${j}`;
	let one = flats.get(key);
	if (!one) {
		const roll = (k: number) => chance(i, j, v.salt * 10 + k);
		one = [(i + 0.15 + 0.7 * roll(0)) * FLAT, (j + 0.15 + 0.7 * roll(1)) * FLAT, (roll(2) - 0.5) * 0.07, (roll(3) - 0.5) * 0.75, (roll(4) - 0.5) * 0.75];
		flats.set(key, one);
	}
	return one;
}

/** How far out of its even shape the rock is there: flats, each tilted its own way, as stone breaks. */
export function crag(v: Vein, u: number, h: number): number {
	const [i0, j0] = [Math.floor(u / FLAT), Math.floor(h / FLAT)];
	let [all, sum] = [0, 0];
	for (let i = i0 - 1; i <= i0 + 1; i++)
		for (let j = j0 - 1; j <= j0 + 1; j++) {
			const [at, up, lies, a, b] = flat(v, i, j);
			const [du, dh] = [u - at, h - up];
			const much = Math.exp(-Math.hypot(du, dh) / EDGE);
			all += much;
			sum += much * (lies + du * a + dh * b);
		}
	return (sum / all) * Math.min(1, (half(v) - Math.abs(u)) / 0.3);
}

/** How far a side is moved out from the outline there. */
function out(v: Vein, u: number, h: number): number {
	const shoulder = Math.max(0, h / top(v, u) - 0.8) / 0.2;
	return crag(v, u, h) - (LEAN * h) / v.high - 0.08 * shoulder ** 2 + BULGE * Math.max(0, 1 - ((2 * u) / v.w) ** 2);
}

/** A point on the untouched rock, `u` across from the middle of its face and `h` up from the foot, in the world, `off` out from it. */
export function face(v: Vein, u: number, h: number, off = 0, to = new Vector3()): Vector3 {
	const [x, z, nx, nz] = ring(v, u);
	const far = out(v, u, h);
	const k = kept(v, x + nx * far, h, z + nz * far);
	return placed(v, (x + nx * far) * k + nx * off, h, (z + nz * far) * k + nz * off, to);
}

/** Where round the front a place `x` across from its middle and `h` up is: what `face` puts there. */
export function across(v: Vein, x: number, h: number): number {
	let u = x;
	for (let k = 0; k < 6; k++) {
		const [rx, rz, nx, nz] = ring(v, u);
		const far = out(v, u, h);
		const at = rx + nx * far;
		u = Math.max(-v.w / 2, Math.min(v.w / 2, u + x - at * kept(v, at, h, rz + nz * far)));
	}
	return u;
}

function placed(v: Vein, x: number, y: number, z: number, to: Vector3): Vector3 {
	const [c, n] = [Math.cos(v.yaw), Math.sin(v.yaw)];
	return to.set(v.x + x * c + z * n, v.foot + y, v.z - x * n + z * c);
}

/** How deep a pit is at a place, its rim broken unevenly. */
function sunk(p: Pit, u: number, h: number): number {
	let [du, dh] = [u - p.u, h - p.h];
	if (p.to) {
		const [a, b] = [p.to[0] - p.u, p.to[1] - p.h];
		const t = Math.max(0, Math.min(1, (du * a + dh * b) / (a * a + b * b || 1)));
		[du, dh] = [du - a * t, dh - b * t];
	}
	const way = Math.atan2(dh, du);
	const far = Math.hypot(du, dh) / (p.wide * (1 + 0.16 * Math.sin(way * 3 + p.u * 40) + 0.1 * Math.sin(way * 5 + p.h * 50)));
	return far >= 1 ? 0 : p.deep * (1 - far * far) ** 0.7;
}

/** The corners of the rock's cells round it, closer together over the front. */
function columns(v: Vein): number[] {
	const T = half(v);
	const side: number[] = [];
	for (let u = FRONT + COARSE; u < T - COARSE / 2; u += COARSE) side.push(u);
	side.push(T);
	return [...[...side].reverse().map((u) => -u), ...Array.from({ length: Math.round((2 * FRONT) / CELL) + 1 }, (_, i) => -FRONT + i * CELL), ...side];
}

/** What the stone's shader is told of a rock at each of so many corners: when the sun is on it, how high its foot is, and a number of its own. */
export function owned(many: number, v: Vein): BufferAttribute {
	// By the sun on its face, as the middle of one in a wall is within the hill.
	const { out } = axes(v);
	const own = [...span(v.x + out.x * (v.d / 2 + 0.6), v.foot + v.high, v.z + out.z * (v.d / 2 + 0.6)), v.foot, chance(v.salt, 2, 610)];
	return new BufferAttribute(new Float32Array(many * 4).map((_, i) => own[i % 4]), 4);
}

/** The rock of one outcrop, which blows leave their mark in. */
export class Rock {
	readonly geometry = new BufferGeometry();
	private readonly cols: number[];
	private readonly tops: number[];
	private readonly outs: Float32Array;
	private readonly keeps: Float32Array;
	/** Where each corner is, and the way it faces. */
	readonly at: Vector3[];
	private readonly normals: Vector3[];

	constructor(readonly v: Vein) {
		this.cols = columns(v);
		this.tops = this.cols.map((u) => top(v, u));
		const wide = this.cols.length;
		this.outs = new Float32Array(wide * (ROWS + 1));
		for (let j = 0; j <= ROWS; j++) this.cols.forEach((u, i) => (this.outs[j * wide + i] = out(v, u, Math.max(0, this.high(i, j)))));
		this.keeps = this.outs.map((far, k) => {
			const [x, z, nx, nz] = ring(v, this.cols[k % wide]);
			return kept(v, x + nx * far, Math.max(0, this.high(k % wide, Math.floor(k / wide))), z + nz * far);
		});
		this.at = Array.from({ length: wide * (ROWS + CAP + 1) }, () => new Vector3());
		this.normals = this.at.map(() => new Vector3());
		const index: number[] = [];
		for (let j = 0; j < ROWS + CAP; j++)
			for (let i = 0; i < wide - 1; i++) {
				const k = j * wide + i;
				index.push(k, k + 1, k + wide + 1, k, k + wide + 1, k + wide);
			}
		this.geometry.setAttribute('position', new BufferAttribute(new Float32Array(this.at.length * 3), 3));
		this.geometry.setAttribute('normal', new BufferAttribute(new Float32Array(this.at.length * 3), 3));
		if (v.cave) this.papered();
		else this.geometry.setAttribute('aOwn', owned(this.at.length, v));
		this.geometry.setIndex(index);
		this.carve([]);
	}

	/** Lays the page's rock round it, the way the walls of the dungeon have theirs: one tile goes all the way round. */
	private papered(): void {
		const { at, cols, geometry, v } = this;
		const wide = cols.length;
		const { right, out } = axes(v);
		const long = 2 * half(v);
		const [uv, along, rise]: number[][] = [[], [], []];
		at.forEach((_, k) => {
			const [i, j] = [k % wide, Math.floor(k / wide)];
			const [, , nx, nz] = ring(v, cols[i]);
			const t = (h: number) => Math.min(1, Math.max(0, h));
			uv.push((Tile.rock + 0.002 + 0.996 * t(cols[i] / long + 0.5)) / TILES, 0.002 + 0.996 * t((this.high(i, j) + sinks(v) + (Math.max(0, j - ROWS) / CAP) * (v.d / 2)) / long));
			along.push(...right.clone().multiplyScalar(nz * long).addScaledVector(out, -nx * long).toArray());
			rise.push(0, long, 0);
		});
		geometry.setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2));
		geometry.setAttribute('aAlong', new BufferAttribute(new Float32Array(along), 3));
		geometry.setAttribute('aRise', new BufferAttribute(new Float32Array(rise), 3));
	}

	/** How high a row is at a column, from the foot. */
	private high(i: number, j: number): number {
		return -sinks(this.v) + (Math.min(j, ROWS) / ROWS) * (this.tops[i] + sinks(this.v));
	}

	/** The rock with these pits in it, slumped if it has `fallen`, or its upper part slid off the lower along a `split`. */
	carve(pits: readonly Pit[], fallen = false, split: Split | null = null): void {
		const { v, cols, at, normals } = this;
		const wide = cols.length;
		const [low, rough] = fallen ? [FALLEN, 2.2] : [1, 1];
		const { right, out: ahead } = axes(v);
		const pivot = new Vector3(v.x, v.foot + v.high / 2, v.z);
		const tips = ahead.clone().multiplyScalar(-(split?.way ?? 1));
		const slid = (by: Split | null, u: number, h: number, to: Vector3): Vector3 => {
			if (!by || h <= parts(by.path, u)) return to;
			to.sub(pivot).applyAxisAngle(tips, by.far * 1.1).add(pivot);
			return to.addScaledVector(right, by.far * by.way).addScaledVector(ahead, -by.far * 0.5).setY(to.y - by.far * 0.3);
		};
		cols.forEach((u, i) => {
			const [x, z, nx, nz] = ring(v, u);
			for (let j = 0; j <= ROWS; j++) {
				const h = this.high(i, j);
				let far = this.outs[j * wide + i] * rough;
				// The deepest at a place counts, or two that meet would go through the rock.
				let deep = 0;
				if (Math.abs(u) < v.w / 2) for (const p of pits) deep = Math.max(deep, sunk(p, u, h));
				far -= deep;
				const k = this.keeps[j * wide + i];
				slid(split, u, h, placed(v, (x + nx * far) * k, h > 0 ? h * low : h, (z + nz * far) * k, at[j * wide + i]));
			}
			const rim = at[ROWS * wide + i];
			for (let j = 1; j <= CAP; j++) {
				const t = j / CAP;
				placed(v, x * 0.2 + summit(v) * v.w * 0.7, v.high * low * (1 + PEAK), 0, at[(ROWS + j) * wide + i]);
				slid(split, u, v.high, at[(ROWS + j) * wide + i]).lerp(rim, 1 - t);
				at[(ROWS + j) * wide + i].y += Math.sin(t * Math.PI) * 0.05 * (0.5 + chance(Math.round(x * 5), Math.round(z * 5), v.salt)) * low;
			}
		});
		const [a, b] = [new Vector3(), new Vector3()];
		for (let j = 0; j <= ROWS + CAP; j++)
			for (let i = 0; i < wide; i++) {
				// The first column and the last are the same corner.
				const [l, r] = [i ? i - 1 : wide - 2, i < wide - 1 ? i + 1 : 1];
				a.subVectors(at[j * wide + r], at[j * wide + l]);
				b.subVectors(at[Math.min(ROWS + CAP, j + 1) * wide + i], at[Math.max(0, j - 1) * wide + i]);
				normals[j * wide + i].crossVectors(a, b).normalize();
				if (normals[j * wide + i].lengthSq() < 0.5) normals[j * wide + i].set(0, 1, 0);
			}
		const [p, n] = [this.geometry.getAttribute('position'), this.geometry.getAttribute('normal')];
		at.forEach((q, k) => p.setXYZ(k, q.x, q.y, q.z));
		normals.forEach((q, k) => n.setXYZ(k, q.x, q.y, q.z));
		p.needsUpdate = n.needsUpdate = true;
		this.geometry.computeBoundingSphere();
	}

	/** A point on the rock as it is drawn now, pits and all, `off` out from it. */
	on(u: number, h: number, off = 0, to = new Vector3()): Vector3 {
		const { cols, tops, at, normals } = this;
		const wide = cols.length;
		let i = 0;
		while (i < wide - 2 && cols[i + 1] <= u) i++;
		const s = Math.max(0, Math.min(1, (u - cols[i]) / (cols[i + 1] - cols[i])));
		const under = sinks(this.v);
		const row = Math.max(0, Math.min(ROWS - 1e-6, ((h + under) / (tops[i] + (tops[i + 1] - tops[i]) * s + under)) * ROWS));
		const j = Math.floor(row);
		const t = row - j;
		const k = j * wide + i;
		// Within the triangle of the cell it is in, as that is flat.
		const [ka, kb, kc] = s >= t ? [1 - s, s - t, t] : [1 - t, s, t - s];
		const [b, c] = s >= t ? [k + 1, k + wide + 1] : [k + wide + 1, k + wide];
		to.set(0, 0, 0).addScaledVector(at[k], ka).addScaledVector(at[b], kb).addScaledVector(at[c], kc);
		return to.addScaledVector(normals[k], off * ka).addScaledVector(normals[b], off * kb).addScaledVector(normals[c], off * kc);
	}
}
