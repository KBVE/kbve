import { describe, expect, it } from 'vitest';
import { BLOCK, CELL } from './dungeon';
import type { Block } from './props';
import { girth, PROPS } from './props';
import { built, points, SIDE, staff } from './station';
import { Builder } from './room';
import { middle, stationOf } from './lift';
import { FLOORS } from './floors';
import { Warren } from './warren';

const room = { x: 3, z: 4 };
/** A block that is rock but for the station, the way to its lift, and one way in. */
const block = (door: [number, number]) => {
	const made = { open: new Uint8Array(BLOCK * BLOCK), props: [], torches: [] } as unknown as Block;
	const dig = (x: number, z: number) => (made.open[z * BLOCK + x] = 1);
	for (let x = 0; x < SIDE; x++) for (let z = 0; z < SIDE; z++) dig(room.x + x, room.z + z);
	dig(room.x, room.z + SIDE);
	dig(...door);
	return made;
};
const DOORS: [number, number][] = [[room.x - 1, room.z], [room.x + 1, room.z - 1], [room.x + SIDE, room.z + 2]];

describe('a station', () => {
	it('is furnished and lit wherever its door is, with nothing in its ways and all of it inside', () => {
		for (const door of DOORS) {
			const made = block(door);
			staff(room, 0, 0, made);
			expect(made.props.filter((p) => p.kind === 'settle').length).toBeGreaterThan(0);
			expect(made.torches).toHaveLength(2);
			const [a, b] = made.torches;
			expect(Math.hypot(a.x - b.x, a.z - b.z)).toBeGreaterThan(CELL * 1.5);
			for (const p of made.props) {
				const [w, d] = girth(p);
				for (const i of [-1, 1]) for (const k of [-1, 1]) expect(made.open[Math.floor((p.z + (k * d) / 2) / CELL) * BLOCK + Math.floor((p.x + (i * w) / 2) / CELL)]).toBe(1);
				if (p.on) continue;
				for (const [x, z] of [door, [room.x, room.z + SIDE]]) {
					const gap = Math.max(Math.abs(p.x - (x + 0.5) * CELL) - w / 2, Math.abs(p.z - (z + 0.5) * CELL) - d / 2);
					expect(gap, `${p.kind} before ${x},${z}`).toBeGreaterThan(CELL / 2 - 0.01);
				}
			}
			for (const t of made.torches) for (const p of made.props) if (PROPS[p.kind].h > 1.5) expect(Math.hypot(p.x - t.x, p.z - t.z)).toBeGreaterThan(1);
		}
	});

	it('has a dial whose floors are evenly round it, in order, whichever there are', () => {
		for (const levels of [2, 4, 9]) {
			const all = Array.from({ length: levels }, (_, n) => points(n, levels));
			for (let n = 1; n < levels; n++) expect(all[n]).toBeLessThan(all[n - 1]);
			expect(all[0]).toBeCloseTo(-all[levels - 1]);
		}
	});

	it('builds nothing over the ways in', () => {
		for (const door of DOORS) {
			const made = block(door);
			const b = new Builder();
			built(b, room, (x, z) => made.open[z * BLOCK + x] === 1, 4);
			const p = b.build().getAttribute('position');
			const middle = { x: (door[0] + 0.5) * CELL, z: (door[1] + 0.5) * CELL };
			for (let i = 0; i < p.count; i++) if (p.getY(i) < 2.4) expect(Math.max(Math.abs(p.getX(i) - middle.x), Math.abs(p.getZ(i) - middle.z))).toBeGreaterThan(0.9);
		}
	});

	it('is square and level on every floor, where the floor is a cave too', () => {
		for (const seed of [1, 2, 3]) {
			const warren = new Warren(seed);
			for (let level = 0; level < FLOORS.length; level++) {
				const low = stationOf(warren.shaft!, level);
				for (let x = low.x; x < low.x + SIDE; x++)
					for (let z = low.z; z < low.z + SIDE; z++) {
						expect(['station', 'window']).toContain(warren.lift(x, z));
						for (const y of [0, 1.5, 3.4]) expect(warren.rock.shift((x + 0.3) * CELL, y, (z + 0.6) * CELL).length()).toBe(0);
					}
				const m = middle(warren.shaft!, level);
				expect(warren.rock.shift(m.x, 1.5, m.z).length()).toBe(0);
			}
		}
	});
});
