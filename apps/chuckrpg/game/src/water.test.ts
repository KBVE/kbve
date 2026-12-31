import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BLOCK, CELL } from './dungeon';
import { FLOORS } from './floors';
import { block } from './layout';
import { hollow } from './modules';
import { APART } from './stairs';
import { RUN, Walker } from './walker';
import { Warren } from './warren';
import { dip, Rings, sheet, STANDS } from './water';

const CAVE = APART * FLOORS.findIndex((f) => f.cave);
const PLACES = Array.from({ length: 120 }, (_, i) => [i % 6, CAVE + (i % 10) - 5, Math.floor(i / 10) - 6] as const);
const wet = PLACES.map(([s, x, z]) => ({ s, x, z, made: block(s, x, z) })).filter(({ made }) => made.pools);
const own = (i: number) => [i % BLOCK, Math.floor(i / BLOCK)];

describe('water', () => {
	it('stands in many of the low places of a cave and in every cavern, and nowhere that was built', () => {
		expect(wet.length / PLACES.length).toBeGreaterThan(0.35);
		for (let seed = 0; seed < 40; seed++)
			for (const [x, z] of [[0, -1], [1, 0], [0, 1], [-1, 0]]) {
				if (hollow(seed, CAVE + x, z)) expect(block(seed, CAVE + x, z).pools).toBeDefined();
				expect(block(seed, x, z).pools).toBeUndefined();
			}
	});

	it('lies on open floor that is no shelf, with nothing standing in it that would float', () => {
		for (const { x: bx, z: bz, made } of wet) {
			made.pools!.cells.forEach((is, i) => {
				if (!is) return;
				expect(made.open[i]).toBe(1);
				expect(made.ledges?.lift[i] ?? 0).toBe(0);
				const [x, z] = own(i);
				for (const p of [...made.props.filter((p) => p.kind !== 'spire'), ...made.heaps]) expect(Math.floor(p.x / CELL) - bx * BLOCK === x && Math.floor(p.z / CELL) - bz * BLOCK === z).toBe(false);
			});
		}
	});

	it('shelves from nothing at its edges, so that no floor is broken off where it meets dry ground', () => {
		for (const { made } of wet.slice(0, 20))
			made.pools!.cells.forEach((is, i) => {
				if (is || !made.open[i] || made.ledges?.lift[i]) return;
				const [x, z] = own(i);
				for (const [a, b] of [[0, 0], [1, 0], [0, 1], [1, 1], [0.5, 0], [0.5, 1], [0, 0.5], [1, 0.5]]) expect(dip(made.pools!, x + a, z + b)).toBe(0);
			});
		const deepest = Math.max(...wet.flatMap(({ made }) => Array.from({ length: 256 }, (_, i) => dip(made.pools!, own(i)[0] + 0.99, own(i)[1] + 0.99))));
		expect(deepest).toBeGreaterThan(0.35);
	});

	it('is drawn just under the floor, and only where the bed is below it', () => {
		const { x, z, made } = wet[0];
		const g = sheet(made.pools!, x, z);
		const at = g.getAttribute('position');
		expect(at.count).toBeGreaterThan(30);
		for (let i = 0; i < at.count; i++) expect(at.getY(i)).toBeCloseTo(-STANDS);
		expect(Math.max(...Array.from(g.getAttribute('aDeep').array))).toBeGreaterThan(0.2);
	});

	it('is waded through slowly, on its bed', () => {
		const { s, x: bx, z: bz, made } = wet[0];
		const w = new Warren(s);
		let [best, deep] = [{ x: 0, z: 0 }, 0];
		made.pools!.cells.forEach((is, i) => {
			const p = { x: (bx * BLOCK + own(i)[0] + 0.9) * CELL, z: (bz * BLOCK + own(i)[1] + 0.9) * CELL };
			if (is && w.wade(p) > deep) [best, deep] = [p, w.wade(p)];
		});
		expect(deep).toBeGreaterThan(0.15);
		const me = new Walker(best.x, best.z, w.footing);
		for (let i = 0; i < 60; i++) me.step(1 / 60, 0, 0);
		expect(me.y).toBeLessThan(-STANDS - 0.15);
		me.step(1 / 60, -1, 0);
		expect((best.x - me.x) * 60).toBeLessThan(RUN * 0.8);
		expect((best.x - me.x) * 60).toBeGreaterThan(RUN * 0.4);
		const down = w.footing.struck(new Vector3(best.x, 1, best.z), new Vector3(best.x, -1, best.z))!;
		expect(down.at.y).toBeLessThan(-STANDS - 0.1);
	});

	it('keeps the newest rings', () => {
		const rings = new Rings();
		for (let i = 0; i < 40; i++) rings.add({ x: i, z: 0 }, 10 + i * 0.01, 1);
		expect(rings.live(10.5)).toBe(16);
		expect(Math.min(...rings.uniform.value.map((r) => r.x))).toBe(24);
		expect(rings.live(20)).toBe(0);
	});
});
