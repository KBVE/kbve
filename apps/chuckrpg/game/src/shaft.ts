import { BLOCK, dice, MODULES, type Cells } from './dungeon';
import type { Shaft } from './lift';
import { halled, hollow, mix } from './modules';
import { APART, flights, LEVELS, MOUTHED, within } from './stairs';

/** How many blocks from the middle of a level it is at most, where there is room for it that near. */
const NEAR = 2;

const known: { seed: number; at: Shaft | null } = { seed: NaN, at: null };

/** Where the lift goes down through every level of a dungeon. */
export function shaft(seed: number): Shaft {
	if (known.seed !== seed || !known.at) [known.seed, known.at] = [seed, place(seed)];
	return known.at;
}

function place(seed: number): Shaft {
	const roll = dice(mix(seed, 0, 0, 29));
	const [i, j] = [1 + roll(MODULES - 3), 3 + roll(MODULES - 5)];
	for (let least = 1, most = NEAR; ; least = ++most) {
		const free: Shaft[] = [];
		for (let own = -most; own <= most; own++)
			for (let bz = -most; bz <= most; bz++)
				if (Math.max(Math.abs(own), Math.abs(bz)) >= least && clear(seed, own, bz)) free.push({ own, bz, i, j });
		if (!free.length) continue;
		// Past the ways in from the valley, which keep to their barrows.
		const k = roll(free.length);
		const found = [...free.slice(k), ...free.slice(0, k)].find((f) => !MOUTHED.some(([x, z]) => x === f.own && z === f.bz));
		if (found) return found;
	}
}

/** Whether a block has neither stairs, a hall nor a cavern on any level. */
const clear = (seed: number, own: number, bz: number) =>
	Array.from({ length: LEVELS }, (_, level) => level * APART + own).every((bx) => !flights(seed, bx, bz) && !halled(seed, bx, bz) && !hollow(seed, bx, bz));

/** The modules it takes of a block, the four of the room to the north of it, and the doors of that: which module each is in, on which side, and what is past it. */
export function dugFor({ i, j }: Shaft, second: boolean): { rock: number[]; room: number[]; doors: { m: number; s: number; past: number }[] } {
	const at = (di: number, dj: number) => (j + dj) * MODULES + i + di;
	const four = (dj: number) => [at(0, dj), at(1, dj), at(0, dj + 1), at(1, dj + 1)];
	const doors = [{ m: at(1, -2), s: 0, past: at(1, -3) }, { m: at(0, -2), s: 3, past: at(-1, -2) }];
	return { rock: four(0), room: four(-2), doors: doors.slice(0, second ? 2 : 1) };
}

/** Its cells and those of its room with the rock round both, by where they are in the block. */
export const about = ({ i, j }: Shaft): Cells => (x, z) => x >= i * 2 && x <= i * 2 + 4 && z >= j * 2 - 4 && z <= j * 2 + 4;

/** Whether a cell of the block is of the room's floor. */
export const floored = ({ i, j }: Shaft): Cells => (x, z) => x > i * 2 && x < i * 2 + 4 && z > j * 2 - 4 && z < j * 2;

/** Whether a cell of a dungeon is of the lift's room, on any level. */
export function built(seed: number): Cells {
	const s = shaft(seed);
	const is = floored(s);
	return (x, z) => {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		return bz === s.bz && within(bx) === s.own && is(x - bx * BLOCK, z - bz * BLOCK);
	};
}
