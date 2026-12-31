import { BLOCK, CELL, type Cells, type Spot } from './dungeon';
import { AROUND, mix } from './modules';
import type { Block } from './props';
import type { Ore } from './valley';
import type { Vein } from './vein';

/** A vein in the wall of a cave, by its block and cell, as marks have it. */
export interface Lode extends Vein {
	id: string;
}

/** How far the face of one stands out of its wall, how deep the rock goes, and how far it is kept from what stands or hangs about, in metres. */
const JUTS = 0.42;
const DEEP = 1.7;
const CLEAR = 1.7;
/** Where whoever works it stands, out from the wall, and how much room there is about them. */
const STANDS = 1.45;
const ROOM = 1.3;
/** How far apart two are at the least, in metres. */
const APART = 7;
/** One block of a cave's passages in how many has none, and how many a cavern has at most. */
const BARREN = 3;
const VAST = 3;

/** What the veins of a cave hold, on its floor, in a cavern and up on its shelves, named as often as each is likely. The hardest to come to is the hardest to work. */
const HOLDS: Record<'floor' | 'cavern' | 'shelf', readonly Ore[]> = {
	floor: ['gather-coal', 'gather-coal', 'gather-coal', 'gather-coal', 'gather-iron-ore', 'gather-iron-ore', 'gather-cobalt-ore', 'gather-cobalt-ore'],
	cavern: ['gather-coal', 'gather-coal', 'gather-iron-ore', 'gather-iron-ore', 'gather-cobalt-ore', 'gather-cobalt-ore', 'gather-adamantine-ore', 'gather-crystal-ore'],
	shelf: ['gather-iron-ore', 'gather-iron-ore', 'gather-cobalt-ore', 'gather-adamantine-ore', 'gather-adamantine-ore', 'gather-crystal-ore', 'gather-crystal-ore'],
};

/** The veins of a block of a cave: one along its passages, and more in a cavern, the first up on its shelves. `keep` is where none may be. */
export function lodes(seed: number, bx: number, bz: number, roll: (n: number) => number, made: Block, keep: Cells): Lode[] {
	const { open, ledges, pools } = made;
	const is = (x: number, z: number) => open[z * BLOCK + x] === 1;
	const high = (x: number, z: number) => ledges?.lift[z * BLOCK + x] ?? 0;
	const level = (x: number, z: number) => !ledges?.lean[z * BLOCK + x] && !pools?.cells[z * BLOCK + x];
	const about: Spot[] = [...made.props, ...made.torches, ...made.heaps, ...(made.fixtures ?? [])];
	const free: { x: number; z: number; dx: number; dz: number; at: Spot; foot: number }[] = [];
	for (let z = 2; z < BLOCK - 2; z++)
		for (let x = 2; x < BLOCK - 2; x++)
			for (const [dx, dz] of AROUND) {
				// The wall is straight for a cell to either side, or its corners would close over the rock.
				const along = [-1, 0, 1].map((k) => [x + k * dz, z + k * dx]);
				if (!along.every(([a, b]) => is(a, b) && !is(a + dx, b + dz) && level(a, b) && !keep(a, b) && high(a, b) === high(x, z))) continue;
				const at = { x: (bx * BLOCK + x + 0.5 + dx / 2) * CELL, z: (bz * BLOCK + z + 0.5 + dz / 2) * CELL };
				const stand = { x: at.x - dx * STANDS, z: at.z - dz * STANDS };
				if (about.every((p) => Math.hypot(p.x - at.x, p.z - at.z) > CLEAR && Math.hypot(p.x - stand.x, p.z - stand.z) > ROOM)) free.push({ x, z, dx, dz, at, foot: high(x, z) });
			}
	const many = ledges ? VAST : roll(BARREN) ? 1 : 0;
	const all: Lode[] = [];
	while (all.length < many && free.length) {
		// The first of a cavern's is up on its shelves, if there is room.
		const up = ledges && !all.length ? free.filter((f) => f.foot > 0) : [];
		const from = up.length ? up : free;
		const [one] = from.splice(roll(from.length), 1);
		if (from !== free) free.splice(free.indexOf(one), 1);
		const { dx, dz, at, foot } = one;
		if (all.some((v) => Math.hypot(v.x - at.x, v.z - at.z) < APART)) continue;
		const held = HOLDS[foot > 0 ? 'shelf' : ledges ? 'cavern' : 'floor'];
		const ore = held[roll(held.length)];
		const back = DEEP / 2 - JUTS;
		all.push({
			id: `${bx},${bz},vein ${one.z * BLOCK + one.x}`,
			x: at.x + dx * back,
			z: at.z + dz * back,
			yaw: Math.atan2(-dx, -dz),
			w: 1.7 + 0.06 * roll(9),
			d: DEEP,
			high: 1.45 + 0.04 * roll(9),
			ore,
			walled: true,
			cave: true,
			foot,
			salt: 1000 + (mix(seed, bx, bz, 61) % 100000) * 4 + all.length,
		});
	}
	return all;
}

/** What of one is in the way of those who walk, and of what flies. */
export function jut({ x, z, yaw, w, d, high, foot }: Vein): { x0: number; x1: number; z0: number; z1: number; y0: number; y1: number } {
	const [ox, oz] = [Math.round(Math.sin(yaw)), Math.round(Math.cos(yaw))];
	const [fx, fz] = [x + (ox * d) / 2, z + (oz * d) / 2];
	// Its corners are round, and it leans back.
	const [half, deep, lean] = [w / 2 - 0.12, JUTS, 0.08];
	const [ax, az] = [fx - ox * lean, fz - oz * lean];
	const [bx, bz] = [fx - ox * deep, fz - oz * deep];
	return { x0: Math.min(ax, bx) - Math.abs(oz) * half, x1: Math.max(ax, bx) + Math.abs(oz) * half, z0: Math.min(az, bz) - Math.abs(ox) * half, z1: Math.max(az, bz) + Math.abs(ox) * half, y0: foot, y1: foot + high };
}
