import { describe, expect, it } from 'vitest';
import { BLOCK, CELL } from './dungeon';
import { block } from './layout';
import { built, shaft } from './shaft';
import { APART, LEVELS } from './stairs';

const SEEDS = Array.from({ length: 60 }, (_, i) => i * 7919 + 1);
const stops = SEEDS.flatMap((seed) => Array.from({ length: LEVELS }, (_, level) => {
	const { own, bz, i, j } = shaft(seed);
	const bx = level * APART + own;
	return { seed, level, bx, bz, i, j, made: block(seed, bx, bz) };
}));

describe('the shaft', () => {
	it('is near the middle of every level but not in the first block, and the same whenever it is asked for', () => {
		for (let seed = 0; seed < 3000; seed++) {
			const { own, bz } = shaft(seed);
			expect(own || bz).toBeTruthy();
			expect(Math.max(Math.abs(own), Math.abs(bz))).toBeLessThanOrEqual(3);
		}
		const first = { ...shaft(5) };
		shaft(6);
		expect(shaft(5)).toEqual(first);
	});

	it('is shut in rock on every level, with a whole room to the north of it that has one or two doors', () => {
		const many = new Set<number>();
		for (const { made, bx, bz, i, j, seed, level } of stops) {
			const open = (x: number, z: number) => !!made.open[z * BLOCK + x];
			for (let x = i * 2; x <= i * 2 + 4; x++) for (let z = j * 2; z <= j * 2 + 4; z++) expect(open(x, z), `${seed} ${level} ${x},${z}`).toBe(false);
			const is = built(seed);
			let ways = 0;
			for (let x = i * 2; x <= i * 2 + 4; x++)
				for (let z = j * 2 - 4; z < j * 2; z++) {
					const inside = x > i * 2 && x < i * 2 + 4 && z > j * 2 - 4;
					expect(is(x + bx * BLOCK, z + bz * BLOCK)).toBe(inside);
					if (inside) expect(open(x, z), `${seed} ${level} ${x},${z}`).toBe(true);
					else if (open(x, z)) {
						ways++;
						const at = { x: (bx * BLOCK + x + 0.5) * CELL, z: (bz * BLOCK + z + 0.5) * CELL };
						expect(made.props.some((p) => p.kind === 'door' && Math.hypot(p.x - at.x, p.z - at.z) < 0.1), `${seed} ${level} door`).toBe(true);
					}
				}
			many.add(ways);
			expect(made.pools?.cells.some((wet, n) => wet && is((n % BLOCK) + bx * BLOCK, Math.floor(n / BLOCK) + bz * BLOCK)) ?? false).toBe(false);
		}
		expect([...many].sort()).toEqual([1, 2]);
	});

	it('has a room that is walked to from every way into its block, with nothing in it', () => {
		for (const { made, bx, bz, i, j, seed, level } of stops) {
			const walls = new Set(made.props.filter((p) => p.kind === 'wall').map((p) => (Math.floor(p.z / CELL) - bz * BLOCK) * BLOCK + Math.floor(p.x / CELL) - bx * BLOCK));
			for (const f of made.fixtures ?? []) walls.add((Math.floor(f.z / CELL) - bz * BLOCK) * BLOCK + Math.floor(f.x / CELL) - bx * BLOCK);
			const from = (j * 2 - 1) * BLOCK + i * 2 + 1;
			const seen = new Set([from]);
			for (const c of seen) for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
				const [x, z] = [(c % BLOCK) + dx, Math.floor(c / BLOCK) + dz];
				const to = z * BLOCK + x;
				if (x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && made.open[to] && !walls.has(to)) seen.add(to);
			}
			const ways = Array.from({ length: BLOCK }, (_, n) => [n, n * BLOCK]).flat().filter((c) => made.open[c]);
			for (const c of ways) expect(seen.has(c), `${seed} ${level}`).toBe(true);
			const is = built(seed);
			const on = [...made.props, ...made.foes, ...made.heaps, ...made.torches].filter((p) => is(Math.floor(p.x / CELL), Math.floor(p.z / CELL)));
			expect(on, `${seed} ${level}`).toEqual([]);
		}
	});
});
