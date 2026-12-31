import { Vector4 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL, type Cells, type Torch } from './dungeon';
import { Glimmer, pool, SIDE, WIDE, type Gate } from './glimmer';

/** A passage along x one cell wide, with a room across it behind a wall of rock. */
const open: Cells = (x, z) => z === 0 || (z === 2 && x > 2);
const torch = { x: 5.5 * CELL, y: 1.9, z: 0.15 } as Torch;
const lit = (p: ReturnType<typeof pool>, x: number, z: number) => p.lit[(Math.floor(z / WIDE) - p.z) * p.across + Math.floor(x / WIDE) - p.x];
const along = (cells: number) => torch.x + cells * CELL;

describe('what a fire lights', () => {
	it('is less the further off, as far as the passage goes, and nothing beyond a wall', () => {
		const p = pool(torch, open, []);
		const all = [0, 1, 2, 3].map((n) => lit(p, along(n), 1.5));
		for (let i = 1; i < all.length; i++) expect(all[i]).toBeLessThan(all[i - 1]);
		expect(all[3]).toBeGreaterThan(0);
		expect(lit(p, torch.x, 2.5 * CELL)).toBe(0);
		// The wall's own edge is as light as the floor by it.
		expect(lit(p, torch.x, -0.3)).toBeGreaterThanOrEqual(all[0]);
	});

	it('ends at a shut door, until that opens', () => {
		let shut = true;
		const gate: Gate = { x: along(1), z: CELL / 2, shut: () => shut };
		const g = new Glimmer(open, () => [gate]);
		const over = new Vector4();
		const at = (x: number) => {
			g.update(torch, [{ torch, left: 1, bright: 1 }], over);
			const [i, j] = [(x - over.x) / WIDE, (1.5 - over.y) / WIDE].map(Math.floor);
			return (g.map.image.data as Uint8Array)[(j * SIDE + i) * 2];
		};
		expect(at(along(0))).toBeGreaterThan(20);
		expect(at(along(2))).toBe(0);
		shut = false;
		expect(at(along(2))).toBeGreaterThan(5);
	});

	it('is left out as a lamp gives it, though the dark is still thinner there, and is gone before what it lies on is', () => {
		const g = new Glimmer(open, () => []);
		const over = new Vector4();
		const most = (from: number, left: number) => {
			g.update({ x: torch.x - from, z: 1 }, [{ torch, left, bright: 1 }], over);
			const d = g.map.image.data as Uint8Array;
			return [0, 1].map((c) => d.reduce((m, v, i) => (i % 2 === c ? Math.max(m, v) : m), 0));
		};
		const [rest, all] = most(5, 1);
		expect(rest).toBe(all);
		expect(most(5, 0)).toEqual([0, all]);
		expect(most(22, 1)[0]).toBeLessThan(rest);
		expect(most(25.6, 1)).toEqual([0, 0]);
	});
});
