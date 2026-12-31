import type { BufferAttribute, BufferGeometry } from 'three';

/** How far to the side of a corner, and how far out along the way it is lifted, what is worn under it is looked for, and the most it is lifted, in metres; a pack stands further out. */
export const NEAR = { aside: 0.04, out: 0.15, most: 0.12 };
export const FAR = { aside: 0.07, out: 0.3, most: 0.3 };
/** How far clear of it the cloth is left, in metres. */
const GAP = 0.008;
/** How many rings of corners about a lifted one are lifted with it. */
const SPREADS = 10;
/** What a cloak is not lifted over: the forearms and hands, which go their own way, the legs below the knee, which push the cloth aside as it swings, and the head and neck but for a hood that is up over them. */
const LOOSE = /^(lowerarm|hand|thumb|index|middle|ring|pinky|calf|foot|ball)/;
const HEAD = /^(head|neck)/;
/** Whether cloth on bone `on` is not lifted over what is worn on bone `bone`, by their names. */
export const passes = (bone: string, on: string): boolean => LOOSE.test(bone) || (HEAD.test(bone) && !HEAD.test(on));

/** Corners as glTF holds them: three numbers to a position and a normal, four bones and weights each. */
export interface Corners {
	position: ArrayLike<number>;
	normal?: ArrayLike<number>;
	joints: ArrayLike<number>;
	weights: ArrayLike<number>;
	index?: ArrayLike<number>;
}

/** The bone a corner is most on. */
function most({ joints, weights }: Corners, i: number): number {
	let [best, top] = [-1, -1];
	for (let k = 0; k < 4; k++) if (weights[i * 4 + k] > top) [best, top] = [joints[i * 4 + k], weights[i * 4 + k]];
	return best;
}

/** How far along its normal each corner of `cloth` must be lifted to clear the corners of `under` that stand out past it, but for those on a bone that `skips` for the bone the corner of the cloth is on, in metres. */
export function lifts(cloth: Corners, under: readonly Corners[], skips: (bone: number, on: number) => boolean, reach = NEAR): Float32Array {
	const CELL = reach.out;
	const grid = new Map<number, number[]>();
	const cell = (x: number, y: number, z: number) => (x + 512) * 1048576 + (y + 512) * 1024 + (z + 512);
	for (const g of under) {
		const at = g.position;
		for (let i = 0; i < at.length / 3; i++) {
			const [x, y, z] = [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]];
			const key = cell(Math.floor(x / CELL), Math.floor(y / CELL), Math.floor(z / CELL));
			if (!grid.has(key)) grid.set(key, []);
			grid.get(key)!.push(x, y, z, most(g, i));
		}
	}
	const { position: at, normal } = cloth;
	const n = at.length / 3;
	const need = new Float32Array(n);
	for (let i = 0; i < n; i++) {
		const [x, y, z] = [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]];
		const [nx, ny, nz] = [normal![i * 3], normal![i * 3 + 1], normal![i * 3 + 2]];
		const [cx, cy, cz] = [Math.floor(x / CELL), Math.floor(y / CELL), Math.floor(z / CELL)];
		const on = most(cloth, i);
		let lift = 0;
		for (let a = -1; a <= 1; a++)
			for (let b = -1; b <= 1; b++)
				for (let c = -1; c <= 1; c++) {
					const near = grid.get(cell(cx + a, cy + b, cz + c));
					if (!near) continue;
					for (let k = 0; k < near.length; k += 4) {
						const [dx, dy, dz] = [near[k] - x, near[k + 1] - y, near[k + 2] - z];
						const t = dx * nx + dy * ny + dz * nz;
						if (t <= -GAP || t > reach.out || t + GAP <= lift) continue;
						if (dx * dx + dy * dy + dz * dz - t * t > reach.aside * reach.aside || skips(near[k + 3], on)) continue;
						lift = t + GAP;
					}
				}
		need[i] = Math.min(reach.most, lift);
	}
	// Corners in one place, either side of a seam of the picture, go together.
	const same = new Map<string, number[]>();
	for (let i = 0; i < n; i++) {
		const key = `${at[i * 3].toFixed(4)} ${at[i * 3 + 1].toFixed(4)} ${at[i * 3 + 2].toFixed(4)}`;
		if (!same.has(key)) same.set(key, []);
		same.get(key)!.push(i);
	}
	const together = () => {
		for (const all of same.values()) {
			const top = Math.max(...all.map((i) => need[i]));
			for (const i of all) need[i] = top;
		}
	};
	together();
	const index = cloth.index!;
	const next: Set<number>[] = Array.from({ length: n }, () => new Set());
	for (let t = 0; t < index.length; t += 3) {
		const [a, b, c] = [index[t], index[t + 1], index[t + 2]];
		next[a].add(b).add(c);
		next[b].add(a).add(c);
		next[c].add(a).add(b);
	}
	for (let pass = 0; pass < SPREADS; pass++) {
		const was = need.slice();
		for (let i = 0; i < n; i++) {
			let sum = 0;
			for (const j of next[i]) sum += was[j];
			need[i] = Math.max(was[i], next[i].size ? sum / next[i].size : 0);
		}
		together();
	}
	return need;
}

/** How wide the columns a cloak hangs by are, how clear of the body it hangs, and how far it flares out for each metre it falls, in metres. */
const COLUMN = 0.04;
const HANGS = 0.012;
const FLARE = 0.2;
/** How many times what it is moved by is evened out with the corners about it. */
const SETTLES = 8;

/** The corners each shares a triangle with, counting those in one place as one. */
function neighbours(at: ArrayLike<number>, index: ArrayLike<number>): number[][] {
	const one = new Map<string, number>();
	const first = Array.from({ length: at.length / 3 }, (_, i) => {
		const key = `${at[i * 3].toFixed(4)} ${at[i * 3 + 1].toFixed(4)} ${at[i * 3 + 2].toFixed(4)}`;
		return one.get(key) ?? one.set(key, i).get(key)!;
	});
	const sets = Array.from({ length: at.length / 3 }, () => new Set<number>());
	for (let t = 0; t < index.length; t += 3) {
		const [a, b, c] = [first[index[t]], first[index[t + 1]], first[index[t + 2]]];
		sets[a].add(b).add(c);
		sets[b].add(a).add(c);
		sets[c].add(a).add(b);
	}
	return first.map((f) => [...sets[f]].filter((j) => j !== f));
}

/**
 * Where each corner of `cloth`, facing +z with y up, hangs: what is behind the body below `top` brought in, column by column, to
 * where a sheet falling from there would rest on `body`, keeping its thickness, but for corners of the body on bones `skips`.
 */
export function settled(cloth: Corners, body: Corners, top: number, skips: (bone: number) => boolean): Float32Array {
	const cell = (x: number, y: number) => [Math.floor(x / COLUMN), Math.floor((top - y) / COLUMN)];
	const back = new Map<number, number[]>();
	for (let i = 0; i < body.position.length / 3; i++) {
		const [x, y, z] = [body.position[i * 3], body.position[i * 3 + 1], body.position[i * 3 + 2]];
		if (y >= top || skips(most(body, i))) continue;
		const [c, r] = cell(x, y);
		const rows = back.get(c) ?? back.set(c, []).get(c)!;
		rows[r] = Math.min(rows[r] ?? Infinity, z);
	}
	const columns = [...back.keys()].sort((a, b) => a - b);
	const fell = new Map<number, number[]>();
	for (const c of columns) {
		const rows = back.get(c)!;
		let low = Infinity;
		fell.set(c, Array.from({ length: rows.length }, (_, r) => (low = Math.min(low, rows[r] ?? Infinity))));
	}
	const hangs = (c: number, r: number) => {
		let [best, far] = [-Infinity, Infinity];
		for (const k of columns) {
			const rows = fell.get(k)!;
			const z = rows[Math.min(r, rows.length - 1)];
			if (z < Infinity && Math.abs(k - c) < far) [best, far] = [z, Math.abs(k - c)];
		}
		return best;
	};
	const at = Float32Array.from(cloth.position);
	const n = at.length / 3;
	const key = (c: number, r: number) => c * 4096 + r;
	const inmost = new Map<number, number>();
	const where: (number | null)[] = [];
	for (let i = 0; i < n; i++) {
		const [x, y, z] = [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]];
		const [c, r] = cell(x, y);
		if (y >= top || !(z < hangs(c, r))) {
			where.push(null);
			continue;
		}
		where.push(key(c, r));
		inmost.set(key(c, r), Math.max(inmost.get(key(c, r)) ?? -Infinity, z));
	}
	const shift = new Map<number, number>();
	for (const [k, z] of inmost) {
		const [c, r] = [Math.floor(k / 4096), k - Math.floor(k / 4096) * 4096];
		shift.set(k, Math.max(0, hangs(c, r) - HANGS - FLARE * (r + 0.5) * COLUMN - z));
	}
	const smooth = new Map<number, number>();
	for (const k of shift.keys()) {
		let [sum, count] = [0, 0];
		for (const d of [-4097, -4096, -4095, -1, 0, 1, 4095, 4096, 4097]) {
			const s = shift.get(k + d);
			if (s === undefined) continue;
			[sum, count] = [sum + s, count + 1];
		}
		smooth.set(k, Math.min(shift.get(k)!, sum / count));
	}
	let by = Float32Array.from(where, (k) => (k === null ? 0 : smooth.get(k)!));
	const next = neighbours(at, cloth.index!);
	for (let pass = 0; pass < SETTLES; pass++) {
		const was = by;
		by = Float32Array.from(was, (d, i) => (next[i].length ? (d + next[i].reduce((sum, j) => sum + was[j], 0) / next[i].length) / 2 : d));
	}
	for (let i = 0; i < n; i++) at[i * 3 + 2] += by[i];
	return at;
}

/** Each corner's normal as its triangles at `at` face, the same for corners in one place. */
export function faced(at: ArrayLike<number>, index: ArrayLike<number>): Float32Array {
	const out = new Float32Array(at.length);
	const p = (i: number) => [at[i * 3], at[i * 3 + 1], at[i * 3 + 2]];
	for (let t = 0; t < index.length; t += 3) {
		const [a, b, c] = [p(index[t]), p(index[t + 1]), p(index[t + 2])];
		const [u, v] = [[0, 1, 2].map((k) => b[k] - a[k]), [0, 1, 2].map((k) => c[k] - a[k])];
		const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
		for (const i of [index[t], index[t + 1], index[t + 2]]) for (let k = 0; k < 3; k++) out[i * 3 + k] += n[k];
	}
	const same = new Map<string, number[]>();
	for (let i = 0; i < at.length / 3; i++) {
		const key = `${at[i * 3].toFixed(4)} ${at[i * 3 + 1].toFixed(4)} ${at[i * 3 + 2].toFixed(4)}`;
		(same.get(key) ?? same.set(key, []).get(key)!).push(i);
	}
	for (const all of same.values()) {
		const n = [0, 1, 2].map((k) => all.reduce((sum, i) => sum + out[i * 3 + k], 0));
		const length = Math.hypot(...n) || 1;
		for (const i of all) out.set(n.map((v) => v / length), i * 3);
	}
	return out;
}

/** A copy of `cloth` with each corner lifted by as much as `need` has for it, the way its `_lift` says or else along its normal. */
export function lofted(cloth: BufferGeometry, need: ArrayLike<number>): BufferGeometry {
	const out = cloth.clone();
	const at = out.getAttribute('position') as BufferAttribute;
	const normal = (out.getAttribute('_lift') ?? out.getAttribute('normal')) as BufferAttribute;
	for (let i = 0; i < at.count; i++) at.setXYZ(i, at.getX(i) + normal.getX(i) * need[i], at.getY(i) + normal.getY(i) * need[i], at.getZ(i) + normal.getZ(i) * need[i]);
	at.needsUpdate = true;
	out.computeBoundingSphere();
	return out;
}

/** Lifts as the bake keeps them, a byte to a corner in steps of two millimetres, and back. */
const STEP = 0.002;
export const packed = (need: Float32Array): Uint8Array => Uint8Array.from(need, (m) => Math.min(255, Math.ceil(m / STEP)));
export const unpacked = (bytes: Uint8Array): Float32Array => Float32Array.from(bytes, (b) => b * STEP);
