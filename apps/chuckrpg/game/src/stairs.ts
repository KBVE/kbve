import { Vector3 } from 'three';
import { BLOCK, CELL, MODULES, SPAN, dice, type Cells } from './dungeon';
import { halled, hollow, mix } from './modules';
import { FLOORS, type Floor } from './floors';
import { Tile, type Builder } from './room';

/** How many levels there are, one for each floor, and how many blocks to the east of one the next is: past where anyone walks, and near enough for a float to be exact. */
export const LEVELS = FLOORS.length;
export const APART = 64;
/** How far a flight goes down, in metres, over how many cells, and in how many steps. Two flights go from one level to the next. */
export const FALL = 3;
const FLIGHT = 3;
const STEPS = 15;
const LONG = FLIGHT * CELL;
const TREAD = LONG / STEPS;
const RISER = FALL / STEPS;
/** The modules at the south-west of where stairs may turn: the columns by whether the level they go down from is even, so that one's way down is clear of its way up, and the rows. */
const COLUMNS = [[1, 2], [4, 5]];
const ROWS = [3, 4, 5, 6];
/** One block in how many has stairs down, and how many blocks from the middle of a level the last may be: further out the levels run into each other. */
const SUNK = 5;
const EDGE = APART / 2 - 4;
/** How high a torch hangs over where they turn, in metres. */
const HANGS = 1.9;
/** How near where they turn the next level is made ready, and how far past the middle of it someone has gone over, in metres. */
const READY = 15;
const PAST = 0.05;

/** Which level a block is of, from 0. */
export const levelOf = (bx: number): number => Math.min(LEVELS - 1, Math.max(0, Math.round(bx / APART)));
/** What the floor a block is of is like. */
export const floorOf = (bx: number): Floor => FLOORS[levelOf(bx)];
/** A block's place from the middle of its level. */
export const within = (bx: number): number => bx - levelOf(bx) * APART;

/**
 * The stairs between two levels, as one of them has it: a flight down, a turn out of sight of both ends, and a flight back beside the
 * first. Each level has the whole of it but the far end, and whoever is half way round the turn is moved to the same place in the other.
 */
export interface Stair {
	/** Whether they go down from this level. */
	down: boolean;
	/** The level they go down from: -1 is the valley, and the one flight from there begins at a doorway. */
	from: number;
	/** The rock they are dug out of and the floor they begin at, by module. */
	rock: number[];
	entry: number;
	/** The low corner of the flight that comes from above, in cells, and how high that begins. */
	x: number;
	z: number;
	top: number;
}

/** How many ways there are in from the valley. */
export const MOUTHS = 3;
/** The blocks of the first level that stairs come down into from the valley, one under each barrow, in the same order. */
export const MOUTHED: readonly (readonly [number, number])[] = [[0, 0], [-2, 0], [-3, 1]];
export const mouths = (_seed: number): readonly (readonly [number, number])[] => MOUTHED;

/** Whether stairs go down from a level in a block, by its place from the middle of that. Both levels ask this, so they agree without either being made. */
function sinks(seed: number, from: number, own: number, bz: number): boolean {
	if (from < 0) return mouths(seed).some(([x, z]) => x === own && z === bz);
	if (from + 1 >= LEVELS || Math.abs(own) > EDGE) return false;
	if (!own && !bz) return true;
	return mix(seed, own, bz, 30 + from) % SUNK === 0 && ![from, from + 1].some((level) => halled(seed, level * APART + own, bz) || hollow(seed, level * APART + own, bz));
}

/** Whether a block has any stairs but those from the valley, which keep out of the lift's way and not it out of theirs. */
export const flights = (seed: number, bx: number, bz: number): boolean => [levelOf(bx) - 1, levelOf(bx)].some((from) => from >= 0 && sinks(seed, from, within(bx), bz));

/** Those of the seed last asked about: they are asked for at every step and for every stone. */
const known = { seed: NaN, blocks: new Map<number, Stair[]>() };

/** The stairs in a block. */
export function stairs(seed: number, bx: number, bz: number): Stair[] {
	if (known.seed !== seed || known.blocks.size > 5000) [known.seed, known.blocks] = [seed, new Map()];
	const key = bx * 2 ** 20 + bz;
	let all = known.blocks.get(key);
	if (!all) known.blocks.set(key, (all = sunk(seed, bx, bz)));
	return all;
}

function sunk(seed: number, bx: number, bz: number): Stair[] {
	const [level, own] = [levelOf(bx), within(bx)];
	return (level ? [level - 1, level] : [0, -1]).flatMap((from) => {
		if (!sinks(seed, from, own, bz)) return [];
		const roll = dice(mix(seed, own, bz, 40 + from));
		// From the valley one is to see a long way down the first hall.
		const [i, j] = from < 0 ? [COLUMNS[1][0], ROWS[ROWS.length - 1]] : [COLUMNS[Math.abs(from % 2)][roll(2)], ROWS[roll(ROWS.length)]];
		const at = (di: number, dj: number) => (j + dj) * MODULES + i + di;
		const down = from === level;
		return { down, from, rock: [at(0, 0), at(1, 0), at(0, -1), at(1, -1)], entry: at(down ? 0 : 1, -2), x: bx * BLOCK + i * 2 + 1, z: bz * BLOCK + j * 2 + 1 - FLIGHT, top: down ? 0 : FALL * 2 };
	});
}

/** The cells of one, without the last of the far flight, which would open on this level's own floor. */
export function dug(s: Stair): [x: number, z: number][] {
	if (s.from < 0) return Array.from({ length: FLIGHT + 1 }, (_, i) => [s.x + 2, s.z + i]);
	const flight = (x: number, whole: boolean) => Array.from({ length: whole ? FLIGHT : FLIGHT - 1 }, (_, i): [number, number] => [x, s.z + FLIGHT - 1 - i]);
	return [...flight(s.x, s.down), ...flight(s.x + 2, !s.down), ...turn(s)];
}
const turn = (s: Stair) => [0, 1, 2].map((i): [number, number] => [s.x + i, s.z + FLIGHT]);

const on = (s: Stair, x: number, z: number) => z >= s.z && z <= s.z + FLIGHT && (x === s.x + 2 || (s.from >= 0 && (x === s.x || (x === s.x + 1 && z === s.z + FLIGHT))));
/** The stairs a cell is of, or null. */
export function stairAt(seed: number, x: number, z: number): Stair | null {
	for (const s of stairs(seed, Math.floor(x / BLOCK), Math.floor(z / BLOCK))) if (on(s, x, z)) return s;
	return null;
}

/** How high the floor is somewhere on them, in metres, along the edges of the steps. */
export function rise(s: Stair, x: number, z: number): number {
	const along = Math.min(LONG, Math.max(0, z - s.z * CELL));
	const gone = x < (s.x + 1.5) * CELL ? along : 2 * LONG - along;
	return s.top - (gone / LONG) * FALL;
}

/** How much it rises with each metre toward +z in a cell. */
export const lean = (s: Stair, x: number, z: number): number => (z === s.z + FLIGHT ? 0 : ((x === s.x ? -1 : 1) * FALL) / LONG);

/** How high the step itself is. */
export function tread(s: Stair, x: number, z: number): number {
	const along = z - s.z * CELL;
	if (along >= LONG) return s.top - FALL;
	const gone = x < (s.x + 1.5) * CELL ? along : 2 * LONG - along;
	return s.top - Math.min(2 * STEPS, Math.floor(gone / TREAD) + 1) * RISER;
}

/** The steps in a cell, or the floor where they turn. */
export function steps(b: Builder, s: Stair, x: number, z: number): void {
	const [lx, hx] = [x * CELL, (x + 1) * CELL];
	const v = (a: number, y: number, c: number) => new Vector3(a, y, c);
	const tile = CELL * 2;
	const flat = (y: number, from: number, to: number) => b.face([v(lx, y, to), v(hx, y, to), v(hx, y, from), v(lx, y, from)], v(0, 1, 0), v(Math.floor(x / 2) * tile, y, Math.floor(z / 2) * tile), v(tile, 0, 0), v(0, 0, tile), Tile.stone);
	if (z === s.z + FLIGHT) return void flat(s.top - FALL, z * CELL, (z + 1) * CELL);
	const way = x === s.x ? 1 : -1;
	for (let i = 0; i < STEPS / FLIGHT; i++) {
		const [from, to] = [z * CELL + i * TREAD, z * CELL + (i + 1) * TREAD];
		const y = tread(s, (x + 0.5) * CELL, (from + to) / 2);
		flat(y, from, to);
		const edge = way > 0 ? from : to;
		const row = ((i * 2 + z) % 7) * 0.5;
		b.face([v(lx, y, edge), v(hx, y, edge), v(hx, y + RISER, edge), v(lx, y + RISER, edge)], v(0, 0, way), v(Math.floor(x / 2) * tile, y - row, edge), v(tile, 0, 0), v(0, tile, 0), Tile.stone);
	}
}

/** The torch where they turn. It is the same one in both levels, so it has the same name. One flight has it half way up. */
export function torchOf(s: Stair): { id: string; x: number; y: number; z: number } {
	if (s.from < 0) return { id: `stair ${s.from},${s.x},${s.z}`, x: (s.x + 3) * CELL - 0.15, y: FALL / 2 + HANGS, z: (s.z + FLIGHT / 2) * CELL };
	return { id: `stair ${s.from},${s.x - s.from * APART * BLOCK - (s.down ? 0 : APART * BLOCK)},${s.z}`, x: (s.x + 1.5) * CELL, y: s.top - FALL + HANGS, z: (s.z + FLIGHT + 1) * CELL - 0.15 };
}

/** How far off the other end is from here: the way to the same place in the level it is in. */
const over = (s: Stair) => new Vector3(APART * SPAN, FALL * 2, 0).multiplyScalar(s.down ? 1 : -1);

/** Where someone near stairs would be in the level at their other end, or null. */
export function ready(seed: number, at: { x: number; z: number }): { x: number; z: number } | null {
	const [bx, bz] = [Math.floor(at.x / SPAN), Math.floor(at.z / SPAN)];
	const far = (s: Stair) => Math.hypot(at.x - (s.x + 1.5) * CELL, at.z - (s.z + FLIGHT) * CELL);
	const near = [-1, 0, 1].flatMap((i) => [-1, 0, 1].flatMap((j) => stairs(seed, bx + i, bz + j))).filter((s) => s.from >= 0 && far(s) < READY).sort((a, b) => far(a) - far(b));
	return near.length ? { x: at.x + over(near[0]).x, z: at.z } : null;
}

/** The stairs whose turn someone has come more than half way round, and how far they are to be moved, or null. */
export function crossing(seed: number, at: { x: number; z: number }): { stair: Stair; by: Vector3 } | null {
	const stair = stairAt(seed, Math.floor(at.x / CELL), Math.floor(at.z / CELL));
	if (!stair || stair.from < 0 || Math.floor(at.z / CELL) !== stair.z + FLIGHT) return null;
	const past = (at.x - (stair.x + 1.5) * CELL) * (stair.down ? 1 : -1);
	return past > PAST ? { stair, by: over(stair) } : null;
}

/** Where whoever comes after someone who has crossed is: out of sight on the flight behind them. */
export const after = (s: Stair, n: number) => ({ x: (s.x + (s.down ? 0 : 2) + (n % 2 ? 0.75 : 0.25)) * CELL, z: (s.z + FLIGHT - 1.4) * CELL });

/** Where they turn and what is past it: those who live in a level do not go there. */
export const bends = (seed: number): Cells => (x, z) => {
	const s = stairAt(seed, x, z);
	return !!s && (s.from < 0 || z === s.z + FLIGHT || x === (s.down ? s.x + 2 : s.x));
};

/** The foot of the wall at the top of a flight from the valley, which the doorway is in: it looks back down the steps. */
export const top = (s: Stair): Vector3 => new Vector3((s.x + 2.5) * CELL, FALL, (s.z + FLIGHT + 1) * CELL);
