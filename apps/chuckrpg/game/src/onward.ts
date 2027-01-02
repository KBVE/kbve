import { BLOCK, CELL, type Spot } from './dungeon';
import { type Fixture, before, blocks } from './fixture';
import { PROPS, type Prop, girth } from './props';
import type { Search } from './search';
import { stairs } from './stairs';
import type { Warren } from './warren';

type Cell = readonly [x: number, z: number];
const FOUR: readonly Cell[] = [[1, 0], [-1, 0], [0, 1], [0, -1]];
/** How far off a way down is looked for, in metres, how many cells are looked at for one, and how many of them in one step. */
const FAR = 62;
const MOST = 3500;
const EACH = 160;
/** What stands higher than this is in the way of what flies, if it is that near the middle of its cell, in metres. */
const TALL = 1.8;
const ASIDE = 0.5;
/** The most the floor may rise or fall from one cell to the next for someone to walk on, in metres. */
const EVEN = 0.05;

const id = (x: number, z: number) => x * 2 ** 20 + z;
const middle = ([x, z]: Cell): Spot => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });

/** Whether a prop is in the middle of its cell, and too high to fly over or, as a cave's spires are, to walk through. */
function amid(p: Prop): boolean {
	if (p.kind === 'door' || p.on || (PROPS[p.kind].h <= TALL && p.kind !== 'spire')) return false;
	const [w, d] = girth(p);
	const off = (v: number) => Math.abs(v - (Math.floor(v / CELL) + 0.5) * CELL);
	return off(p.x) < w / 2 + ASIDE && off(p.z) < d / 2 + ASIDE;
}

/** Whether the floor goes on evenly from a cell to the next: round by the ramp of a shelf and not up its side. */
export function even({ bed }: Pick<Warren, 'bed'>, x: number, z: number, dx: number, dz: number): boolean {
	const edge = (dz ? [Math.max(z, z + dz)] : [z, z + 1]).map((v) => v * CELL);
	return edge.every((at) => Math.abs(bed(x, z, at) - bed(x + dx, z + dz, at)) < EVEN);
}

/** The shortest way over the floor to the nearest stairs down and past where they turn: only through blocks that are laid out, through doors, shut or not, and through a shut gate only from the side its bolt is on. */
export function* onward(warren: Pick<Warren, 'bed' | 'block' | 'laid' | 'lift' | 'moved' | 'near' | 'open' | 'seed' | 'stair' | 'standing'>, from: Spot): Search<Spot[] | null> {
	/** The cells one is led to, and those past each. */
	const ends = new Map<number, Cell[]>();
	const full = new Set<number>();
	const gates = new Map<number, Fixture>();
	const cell = (p: Spot) => id(Math.floor(p.x / CELL), Math.floor(p.z / CELL));
	for (const { bx, bz } of warren.near(from, FAR)) {
		if (!warren.laid(bx, bz)) continue;
		const { fixtures = [], props } = warren.block(bx, bz);
		for (const p of props) if (amid(p) && warren.standing(p)) full.add(cell(p));
		for (const f of fixtures) if (f.kind === 'gate' && blocks(f, warren.moved(f))) gates.set(cell(f), f);
		for (const s of stairs(warren.seed, bx, bz)) if (s.down) ends.set(id(s.x, s.z - 1), [[s.x, s.z], [s.x, s.z + 1], [s.x, s.z + 2], [s.x, s.z + 3], [s.x + 1, s.z + 3], [s.x + 2, s.z + 3], [s.x + 2, s.z + 2]]);
	}
	if (!ends.size) return null;
	const free = (x: number, z: number) => warren.laid(Math.floor(x / BLOCK), Math.floor(z / BLOCK)) && warren.open(x, z) && !warren.stair(x, z) && !warren.lift(x, z) && !full.has(id(x, z));
	/** Whether one can walk from a cell, or from `at` in it, to the next, and through no gate that only opens from beyond. */
	const leads = (x: number, z: number, dx: number, dz: number, at: Spot) => {
		const opens = (gate: Fixture) => gate.bolted && before(gate, at) > 0;
		const [own, gate] = [gates.get(id(x, z)), gates.get(id(x + dx, z + dz))];
		if (gate && !opens(gate)) return false;
		if (own && !opens(own) && before(own, at) * before(own, middle([x + dx, z + dz])) < 0) return false;
		return even(warren, x, z, dx, dz);
	};
	const queue: Cell[] = [[Math.floor(from.x / CELL), Math.floor(from.z / CELL)]];
	const back = new Map<number, number>([[id(...queue[0]), -1]]);
	for (let k = 0; k < queue.length && k < MOST; k++) {
		if (k % EACH === EACH - 1) yield;
		const [x, z] = queue[k];
		const past = ends.get(id(x, z));
		if (past) {
			const out: Cell[] = [];
			for (let i = k; i >= 0; i = back.get(id(...queue[i]))!) out.push(queue[i]);
			return [...out.reverse(), ...past].map(middle);
		}
		for (const [dx, dz] of FOUR) {
			const to = id(x + dx, z + dz);
			if (back.has(to) || !free(x + dx, z + dz) || !leads(x, z, dx, dz, k ? middle([x, z]) : from)) continue;
			back.set(to, k);
			queue.push([x + dx, z + dz]);
		}
	}
	return null;
}

