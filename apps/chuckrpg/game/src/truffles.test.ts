import { describe, expect, it } from 'vitest';
import { GROVES, REACH, ROOTS, Rooting } from './truffles';
import { HAMLET, flooded, ground, road, woods } from './valley';

const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Someone who walks whichever way smells stronger, and digs where none does. */
const roots = (seed: number) => {
	const w = new Rooting(ROOTS, 0, dice(seed));
	let [x, z, walked] = [0, 0, 0];
	while (!w.finished && !w.spoiled && walked < 400) {
		const ways = Array.from({ length: 8 }, (_, k) => [x + Math.cos(k * 0.785) * 0.4, z + Math.sin(k * 0.785) * 0.4]);
		const best = ways.reduce((a, b) => (w.smell(b[0], b[1]) > w.smell(a[0], a[1]) ? b : a));
		if (w.smell(best[0], best[1]) > w.smell(x, z)) [x, z, walked] = [best[0], best[1], walked + 0.4];
		else if (w.digs(x, z) === null) break;
	}
	return { w, walked };
};

describe('rooting out truffles', () => {
	it('finds all for whoever follows their nose', () => {
		for (let seed = 1; seed < 40; seed++) {
			const { w, walked } = roots(seed);
			expect([w.spotless, walked < 45], String(seed)).toEqual([true, true]);
			expect(w.hid.every((h) => Math.hypot(h.x, h.z) <= REACH)).toBe(true);
		}
	});
	it('is spoiled by digging anywhere, and digs no hole twice', () => {
		const w = new Rooting(ROOTS, 0, dice(3));
		for (let k = 0; k < 12; k++) w.digs(20 + k, 20);
		expect([w.spoiled, w.holes.length]).toEqual([true, 7]);
		const one = new Rooting(ROOTS, 0, dice(3));
		expect([one.digs(20, 20), one.digs(20, 20.1)]).toEqual(['nothing', null]);
	});
	it('is done in woods, off the road and out of the water and the village', () => {
		expect(GROVES.length).toBeGreaterThan(1);
		for (const g of GROVES) {
			expect(woods().filter((t) => Math.hypot(t.x - g.x, t.z - g.z) < REACH + 4).length).toBeGreaterThan(2);
			expect(Math.abs(g.x - road(g.z))).toBeGreaterThan(REACH);
			expect(HAMLET.every((h) => Math.hypot(h.x - g.x, h.z - g.z) > REACH + 6)).toBe(true);
			for (let a = 0; a < 12; a++) for (const r of [2, 4, REACH]) {
				const p = { x: g.x + r * Math.cos(a * 0.5236), z: g.z + r * Math.sin(a * 0.5236) };
				expect(flooded(p.x, p.z)).toBe(0);
				expect(Math.abs(ground(p) - ground(g)) / r).toBeLessThan(0.4);
			}
		}
	});
});
