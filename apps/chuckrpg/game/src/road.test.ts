import { describe, expect, it } from 'vitest';
import { BLOCK, CELL } from './dungeon';
import { block } from './layout';
import { PROPS } from './props';
import { stairs } from './stairs';
import { Warren } from './warren';

const PLACES = Array.from({ length: 400 }, (_, i) => [i % 7, (i % 20) - 10, Math.floor(i / 20) - 10] as const);

describe('a road', () => {
	it('is two cells wide all along, and its arches stand between walls', () => {
		let [roads, arches] = [0, 0];
		for (const [seed, bx, bz] of PLACES) {
			const { arches: over, open, tall } = block(seed, bx, bz);
			const on = (of: Uint8Array, x: number, z: number) => x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && of[z * BLOCK + x] === 1;
			if (tall.some(Boolean)) roads++;
			tall.forEach((t, c) => {
				if (!t) return;
				const [x, z] = [c % BLOCK, Math.floor(c / BLOCK)];
				expect(open[c]).toBe(1);
				expect([[0, 0], [-1, 0], [0, -1], [-1, -1]].some(([i, j]) => [[0, 0], [1, 0], [0, 1], [1, 1]].every(([k, l]) => on(tall, x + i + k, z + j + l)))).toBe(true);
			});
			for (const a of over) {
				arches++;
				const across = [-1.5, -0.5, 0.5, 1.5].map((k) => {
					const [x, z] = a.turned ? [a.x, a.z + k * CELL] : [a.x + k * CELL, a.z];
					return on(open, Math.floor(x / CELL) - bx * BLOCK, Math.floor(z / CELL) - bz * BLOCK);
				});
				expect(across).toEqual([false, true, true, false]);
			}
		}
		expect(roads / PLACES.length).toBeGreaterThan(0.5);
		expect(arches).toBeGreaterThan(roads);
	});

	it('is not the only way to the stairs down', () => {
		const spread = (from: number, on: (c: number) => boolean) => {
			const far = new Map([[from, 0]]);
			for (const [c, d] of far) {
				const [x, z] = [c % BLOCK, Math.floor(c / BLOCK)];
				for (const [i, k] of [[x + 1, z], [x - 1, z], [x, z + 1], [x, z - 1]]) {
					const to = k * BLOCK + i;
					if (i >= 0 && k >= 0 && i < BLOCK && k < BLOCK && on(to) && !far.has(to)) far.set(to, d + 1);
				}
			}
			return far;
		};
		for (let seed = 0; seed < 300; seed++) {
			const { head, open, tall } = block(seed, 0, 0);
			const [down] = stairs(seed, 0, 0);
			const entry = (down.z - 1) * BLOCK + down.x;
			const start = Math.floor(head!.z / CELL) * BLOCK + Math.floor(head!.x / CELL);
			const along = spread(entry, (c) => tall[c] === 1);
			const between = (c: number) => tall[c] === 1 && along.get(c)! > 3 && along.get(c)! < along.get(start)! - 3;
			expect(spread(start, (c) => open[c] === 1 && !between(c)).has(entry)).toBe(true);
		}
	});

	it('turns round a well in some places, with room to pass on every side and a fire over it', () => {
		let wells = 0;
		for (const [seed, bx, bz] of PLACES) {
			const { open, props, torches } = block(seed, bx, bz);
			for (const p of props.filter((p) => p.kind === 'well')) {
				wells++;
				for (let i = -1; i < 2; i++) for (let k = -1; k < 2; k++) expect(open[(Math.floor(p.z / CELL) + k - bz * BLOCK) * BLOCK + Math.floor(p.x / CELL) + i - bx * BLOCK]).toBe(1);
				expect(torches.some((t) => t.hangs && t.x === p.x && t.z === p.z)).toBe(true);
				for (const q of props) if (q !== p) expect(Math.hypot(q.x - p.x, q.z - p.z)).toBeGreaterThan((PROPS.well.w + PROPS[q.kind].w) / 2 + 0.6);
			}
		}
		expect(wells / PLACES.length).toBeGreaterThan(0.2);
	});

	it('begins where the player does, who looks along it, and ends at the stairs down', () => {
		let [found, long] = [0, 0];
		for (let seed = 0; seed < 60; seed++) {
			const w = new Warren(seed);
			const { head, tall } = w.block(0, 0);
			if (!head) continue;
			found++;
			expect(Math.hypot(w.start.x - head.x, w.start.z - head.z)).toBeLessThan(CELL);
			expect(w.outlook).toBe(head.yaw);
			const [down] = stairs(seed, 0, 0);
			const entry = (down.z - 1) * BLOCK + down.x;
			expect(tall[entry]).toBe(1);
			const far = (n: number) => tall[Math.floor((head.z - Math.cos(head.yaw) * CELL * n) / CELL) * BLOCK + Math.floor((head.x - Math.sin(head.yaw) * CELL * n) / CELL)];
			if (far(6)) long++;
			const ahead = { x: head.x - Math.sin(head.yaw) * CELL, z: head.z - Math.cos(head.yaw) * CELL };
			expect(tall[Math.floor(ahead.z / CELL) * BLOCK + Math.floor(ahead.x / CELL)]).toBe(1);
		}
		expect(found).toBe(60);
		expect(long).toBeGreaterThan(50);
	});
});
