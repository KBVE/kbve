import { describe, expect, it } from 'vitest';
import { COMBS, Drawing, HIVES, KEEPS } from './bees';
import { GARDEN, bedAt } from './farming';
import { HAMLET, ground, road, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Someone who lets go when the bees are roused or not, and puffs once they are so angry. */
const keeps = (seed: number, minds: boolean, puffs: number) => {
	const w = new Drawing(KEEPS, 0, dice(seed));
	let t = 0;
	for (; t < 90 && !w.finished && !w.spoiled; t += DT) w.step(DT, { holds: !minds || !w.roused, strikes: w.anger > puffs });
	return { w, t };
};

describe('keeping bees', () => {
	it('gives all its combs to whoever stops while they are roused and is sparing with smoke', () => {
		for (let seed = 1; seed < 20; seed++) {
			const { w, t } = keeps(seed, true, 0.65);
			expect([w.spotless, w.drawn, t < 40], String(seed)).toEqual([true, COMBS, true]);
		}
	});
	it('stings whoever draws on with no smoke, and spoils for whoever has too much', () => {
		for (let seed = 1; seed < 20; seed++) expect(keeps(seed, false, 9).w.flaws).toBeGreaterThan(0);
		const w = new Drawing(KEEPS, 0, dice(4));
		for (let k = 0; k < 12; k++) w.step(DT, { holds: false, strikes: true });
		expect(w.spoiled).toBe(true);
	});
	it('stands on level ground by the garden, clear of beds, walls, trees and the road', () => {
		expect(HIVES.length).toBeGreaterThan(1);
		for (const { x, z } of HIVES) {
			expect(bedAt(x, z)).toBeNull();
			expect(Math.hypot(x - GARDEN.x, z - GARDEN.z)).toBeLessThan(16);
			for (const [a, b] of [[0.35, 0], [-0.35, 0], [0, 0.35], [0, -0.35]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
			expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.6 && Math.abs(z - w.z) < w.d / 2 + 0.6))).toBe(false);
			expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.5)).toBe(true);
			expect(Math.abs(x - road(z))).toBeGreaterThan(3);
		}
	});
});
