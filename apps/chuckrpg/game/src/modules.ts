import { CELL, MODULES, SPAN, type Spot } from './dungeon';
import type { Block } from './props';
import { floorOf, MOUTHED, stairs, within as inLevel } from './stairs';

/** What two modules share: nothing, a doorway, or the one room they are both in. */
export const Side = { wall: 0, door: 1, wide: 2 } as const;

export const AROUND = [[0, -1], [1, 0], [0, 1], [-1, 0]] as const;

/** A number from a place, the same whoever asks and in whatever order. */
export function mix(seed: number, x: number, z: number, salt: number): number {
	let h = 0;
	// One at a time, since numbers combined at once give two places the same.
	for (const part of [seed, x, z, salt]) {
		h = Math.imul(h ^ part ^ 0x9e3779b9, 0x85ebca6b);
		h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
		h ^= h >>> 16;
	}
	return h >>> 0;
}

/** Sets a module's side and the same side of whichever is across it. */
export function join(sides: Int8Array, m: number, s: number, side: number): void {
	sides[m * 4 + s] = side;
	const to = across(m, s);
	if (to >= 0) sides[to * 4 + ((s + 2) % 4)] = side;
}

export function across(m: number, s: number): number {
	const [x, z] = [(m % MODULES) + AROUND[s][0], Math.floor(m / MODULES) + AROUND[s][1]];
	return x < 0 || z < 0 || x >= MODULES || z >= MODULES ? -1 : z * MODULES + x;
}

/** All that can be walked to from `from`, or everything there is a straight way to dig to when `dig`, but never through `rock`. */
export function reach(sides: Int8Array, from: number, rock: number[], dig = false): Int16Array {
	const back = new Int16Array(MODULES * MODULES).fill(-1);
	back[from] = from;
	const queue = [from];
	for (const m of queue)
		for (let s = 0; s < 4; s++) {
			const to = across(m, s);
			if (to < 0 || back[to] >= 0 || rock.includes(to) || (!dig && !sides[m * 4 + s])) continue;
			back[to] = m;
			queue.push(to);
		}
	return back;
}

/** How many modules off each is from `from` on foot, or -1. */
export function paces(sides: Int8Array, from: number, rock: number[]): Int16Array {
	const back = reach(sides, from, rock);
	const far = new Int16Array(back.length).fill(-1);
	const count = (m: number): number => (m === from ? 0 : far[m] >= 0 ? far[m] : (far[m] = count(back[m]) + 1));
	for (let m = 0; m < far.length; m++) if (back[m] >= 0) far[m] = count(m);
	return far;
}

/** Opens a lesser way from near the start of a line of modules to its end that keeps off it between, and clear of the `beside` modules where it can, with as little dug as can be. */
export function bypass(sides: Int8Array, line: number[], beside: (m: number) => boolean, rock: number[]): void {
	const [from, to] = [line.slice(0, 2), line[line.length - 1]];
	const cost = new Map(from.map((m) => [m, 0]));
	const back = new Map<number, [number, number]>();
	const queue = [...from];
	while (queue.length) {
		const m = queue.splice(queue.reduce((a, q, i) => (cost.get(q)! < cost.get(queue[a])! ? i : a), 0), 1)[0];
		if (m === to) {
			for (let at = m; back.has(at); ) {
				const [was, s] = back.get(at)!;
				if (!sides[was * 4 + s]) join(sides, was, s, Side.door);
				at = was;
			}
			return;
		}
		for (let s = 0; s < 4; s++) {
			const next = across(m, s);
			if (next < 0 || rock.includes(next) || (line.includes(next) && next !== to)) continue;
			// A wall to dig through is as long a way as three modules more.
			const far = cost.get(m)! + (sides[m * 4 + s] ? 1 : 4) + (beside(next) ? 4 : 0);
			if (far >= (cost.get(next) ?? Infinity)) continue;
			cost.set(next, far);
			back.set(next, [m, s]);
			if (!queue.includes(next)) queue.push(next);
		}
	}
}

/** Where the player starts: at the head of the first block's road, or on the floor nearest its middle. */
export function first({ floor, head }: Pick<Block, 'floor' | 'head'>): Spot {
	if (head) return { x: head.x, z: head.z };
	const far = (p: Spot) => Math.hypot(p.x - SPAN / 2, p.z - SPAN / 2);
	return floor.reduce((a, b) => (far(b) < far(a) ? b : a));
}

/** How far from there the nearest foe may stand, in metres. */
export const PEACE = 9;

/** Marks rock that nothing else may be dug into. */
export const KEPT = -2;

/** Where someone who comes down into a block steps off the stairs, if it has any from above. */
export function landing(seed: number, bx: number, bz: number): Spot | null {
	const up = stairs(seed, bx, bz).find((s) => !s.down);
	return up ? { x: (up.x + 2.5) * CELL, z: (up.z - 0.5) * CELL } : null;
}

/** Where in a block someone comes into its level and is to have some peace, if it is there. */
export function haven(seed: number, bx: number, bz: number, made: Pick<Block, 'floor' | 'head'>): Spot | null {
	return landing(seed, bx, bz) ?? (inLevel(bx) || bz ? null : first(made));
}

/** One block in how many has a great hall, away from the start. */
const RARE = 9;

/** Whether a block is one great cavern: in a cave the one across the first from its hall is, and some of those further off. */
export function hollow(seed: number, bx: number, bz: number): boolean {
	if (!floorOf(bx).cave || halled(seed, bx, bz)) return false;
	const own = inLevel(bx);
	const [x, z] = AROUND[(mix(seed, bx - own, 0, 11) + 2) % 4];
	return (own === x && bz === z) || (Math.abs(own) + Math.abs(bz) > 2 && mix(seed, bx, bz, 23) % OFTEN === 0);
}

/** One block of a cave in how many is a cavern. */
const OFTEN = 5;

/** Whether a block has a hall: one of the four beside the first of each level always does. */
export function halled(seed: number, bx: number, bz: number): boolean {
	const own = inLevel(bx);
	if (!own && !bz) return false;
	if (own === bx && MOUTHED.some(([x, z]) => x === own && z === bz)) return false;
	const [x, z] = AROUND[mix(seed, bx - own, 0, 11) % 4];
	return (own === x && bz === z) || (Math.abs(own) + Math.abs(bz) > 2 && mix(seed, bx, bz, 12) % RARE === 0);
}
