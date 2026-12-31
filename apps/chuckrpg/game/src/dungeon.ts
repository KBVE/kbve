import { Vector3 } from 'three';
import { HIGH, type Face } from './room';

/** A cell's side, in metres. */
export const CELL = 2.4;
/** A block's side in modules, in cells and in metres. A module is a post, two edges and a middle, a cell each. */
export const MODULES = 8;
export const BLOCK = MODULES * 2;
export const SPAN = BLOCK * CELL;
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]] as const;

export interface Spot {
	x: number;
	z: number;
}

export interface Torch extends Spot {
	y: number;
	/** Whether it is a fire hung in the middle of a hall, and lights all round it. */
	hangs?: boolean;
	/** Whether it is the flame of a great candle. */
	wax?: boolean;
}

/** A level: whether a cell of it is floor. */
export type Cells = (x: number, z: number) => boolean;

/** Integer steps only, so a seed gives the same level on every machine. */
export function dice(seed: number): (sides: number) => number {
	let s = seed >>> 0;
	return (sides) => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = Math.imul(s ^ (s >>> 15), s | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) % sides;
	};
}

/** Keeps a circle of `r`, under half a cell, out of the walls. */
export function keepIn(open: Cells, at: Spot, r: number): void {
	let cx = Math.floor(at.x / CELL);
	let cz = Math.floor(at.z / CELL);
	if (!open(cx, cz)) {
		// Shoved right into a wall: back through the nearest open side.
		const gap = ([dx, dz]: readonly [number, number]) => (dx ? (dx > 0 ? (cx + 1) * CELL - at.x : at.x - cx * CELL) : dz > 0 ? (cz + 1) * CELL - at.z : at.z - cz * CELL);
		const ways = SIDES.filter(([dx, dz]) => open(cx + dx, cz + dz)).sort((a, b) => gap(a) - gap(b));
		if (!ways.length) return;
		cx += ways[0][0];
		cz += ways[0][1];
	}
	const [x0, z0] = [cx * CELL, cz * CELL];
	at.x = Math.min(x0 + CELL - (open(cx + 1, cz) ? 0 : r), Math.max(x0 + (open(cx - 1, cz) ? 0 : r), at.x));
	at.z = Math.min(z0 + CELL - (open(cx, cz + 1) ? 0 : r), Math.max(z0 + (open(cx, cz - 1) ? 0 : r), at.z));
	for (const dx of [-1, 1])
		for (const dz of [-1, 1]) {
			if (open(cx + dx, cz + dz)) continue;
			const [ox, oz] = [at.x - (dx > 0 ? x0 + CELL : x0), at.z - (dz > 0 ? z0 + CELL : z0)];
			const far = Math.hypot(ox, oz);
			if (far >= r || far === 0) continue;
			at.x += (ox / far) * (r - far);
			at.z += (oz / far) * (r - far);
		}
}

/** The yaw that looks the furthest from where the player starts. */
export function outlook(open: Cells, start: Spot): number {
	const far = SIDES.map(([dx, dz]) => {
		let [x, z, n] = [Math.floor(start.x / CELL), Math.floor(start.z / CELL), 0];
		while (n < 20 && open((x += dx), (z += dz))) n++;
		return n;
	});
	const [dx, dz] = SIDES[far.indexOf(Math.max(...far))];
	return Math.atan2(-dx, -dz);
}

/** A floor that is not at 0: how high it is at a place in a cell, and how much it rises with each metre toward +z. */
export interface Slope {
	y: (x: number, z: number) => number;
	lean: number;
}

/** Where something flying from `from` to `to` first meets the level, walked cell by cell, or null. */
export function struck(open: Cells, from: Vector3, to: Vector3, high: (x: number, z: number) => number = () => HIGH, slope: (x: number, z: number) => Slope | null = () => null): Face | null {
	const line = to.clone().sub(from);
	const way = line.clone();
	const cell = new Vector3(Math.floor(from.x / CELL), 0, Math.floor(from.z / CELL));
	if (!open(cell.x, cell.z)) return null;
	for (;;) {
		const lo = new Vector3(cell.x * CELL, 0, cell.z * CELL);
		const hi = new Vector3(lo.x + CELL, high(cell.x, cell.z), lo.z + CELL);
		// Over a slope heights are from its floor, which makes it flat.
		const under = slope(cell.x, cell.z);
		const foot = (z: number) => under?.y((cell.x + 0.5) * CELL, z) ?? 0;
		const base = under ? foot((cell.z + 0.5) * CELL) + under.lean * (from.z - (cell.z + 0.5) * CELL) : 0;
		way.y = line.y - (under?.lean ?? 0) * line.z;
		let [first, axis] = [Infinity, 0];
		for (let k = 0; k < 3; k++) {
			const go = way.getComponent(k);
			if (!go) continue;
			const t = ((go > 0 ? hi : lo).getComponent(k) - from.getComponent(k) + (k === 1 ? base : 0)) / go;
			if (t < first) [first, axis] = [t, k];
		}
		// Written so that a NaN ends it too.
		if (!(first <= 1)) return null;
		const on = Math.sign(way.getComponent(axis));
		const next = cell.clone().setComponent(axis, cell.getComponent(axis) + on);
		let cliff: number | null = null;
		if (axis !== 1 && open(next.x, next.z)) {
			const [y, x, z] = [from.y + line.y * first, from.x + line.x * first, from.z + line.z * first];
			const floor = slope(next.x, next.z)?.y(x, z) ?? 0;
			if (y < floor - 1e-4) cliff = floor;
			else if (y < floor + high(next.x, next.z)) {
				cell.copy(next);
				continue;
			}
		}
		const plane = (on > 0 ? hi : lo).getComponent(axis);
		const at = from.clone().addScaledVector(line, Math.max(0, first)).setComponent(axis, plane);
		const normal = new Vector3().setComponent(axis, -on);
		[lo, hi].forEach((c) => c.setComponent(axis, plane));
		if (under) {
			const up = foot(at.z);
			if (axis === 1) [at.y, normal.z] = [plane + up, on * under.lean];
			[lo.y, hi.y] = [lo.y + up, hi.y + up];
		}
		if (cliff !== null) hi.y = cliff;
		return { at, normal: normal.normalize(), lo, hi };
	}
}

/** How much further off than it is a torch behind walls may count as, in metres. */
const BEHIND = 9;

/** How much further off each torch counts as, by how far round the walls the way to it goes. Doors are no walls: what is behind them is lit before they open. */
export function detour(open: Cells, at: Spot): (torch: Spot) => number {
	const start = [Math.floor(at.x / CELL), Math.floor(at.z / CELL)] as const;
	const steps = new Map([[`${start}`, 0]]);
	const queue: (readonly [number, number])[] = [start];
	for (const [x, z] of queue) {
		const n = steps.get(`${x},${z}`)! + 1;
		if (n > 12) break;
		for (const [dx, dz] of SIDES) {
			const to = [x + dx, z + dz] as const;
			if (steps.has(`${to}`) || !open(...to)) continue;
			steps.set(`${to}`, n);
			queue.push(to);
		}
	}
	return (t) => {
		const [x, z] = [Math.floor(t.x / CELL), Math.floor(t.z / CELL)];
		const n = steps.get(`${x},${z}`);
		if (n === undefined) return BEHIND;
		return Math.min(BEHIND, (n - Math.abs(x - start[0]) - Math.abs(z - start[1])) * CELL);
	};
}

/** A torch to light by, and how far off it counts as. */
export interface Lit {
	torch: Torch;
	bright: number;
	far: number;
}

/** How much nearer a hung fire counts, since it lights the whole of its hall. */
const HUNG = 0.35;

/**
 * The torches to light by, nearest first. The shader has few lamps, so each fades out
 * as it comes to be the next one dropped, and none is seen to go.
 */
export function nearest(torches: Torch[], at: Spot, lamps: number, more: (torch: Torch) => number = () => 0): Lit[] {
	const by = torches.map((torch) => ({ torch, far: Math.hypot(torch.x - at.x, torch.z - at.z) * (torch.hangs ? HUNG : 1) + more(torch) })).sort((a, b) => a.far - b.far);
	const cut = by[lamps]?.far ?? Infinity;
	return by.slice(0, lamps).map(({ torch, far }) => ({ torch, far, bright: Math.min(1, (cut - far) / 3) }));
}
