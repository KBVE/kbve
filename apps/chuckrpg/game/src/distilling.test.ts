import { describe, expect, it } from 'vitest';
import { Distilling, RUN, RUNS, STILL } from './distilling';
import { HAMLET, ground, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Someone who fans while it is cooler than `warm`, and changes flasks so many seconds after the drip does. */
const runs = (seed: number, warm: number, after: number, minds = true) => {
	const w = new Distilling(RUNS[0], 0, dice(seed));
	let [t, off] = [0, 0];
	for (; t < 90 && !w.finished && !w.spoiled; t += DT) {
		off = w.clear > 0.5 !== w.keeps ? off + DT : 0;
		w.step(DT, { holds: w.heat < warm, strikes: minds && off > after });
	}
	return { w, t };
};

describe('a run of the still', () => {
	it('is clean for whoever keeps it warm and changes the flask as the drip clears', () => {
		for (let seed = 1; seed < 20; seed++) {
			const { w, t } = runs(seed, 0.6, 0.3);
			expect([w.spotless, w.kept > 0.35, t < 30], String(seed)).toEqual([true, true, true]);
		}
	});
	it('is spoiled for whoever never changes it, and boils over for whoever fans on', () => {
		expect(runs(2, 0.6, 0, false).w.spoiled).toBe(true);
		expect(runs(2, 2, 0.3).w.flaws).toBeGreaterThan(0);
	});
	it('does not run cold', () => {
		expect(runs(2, RUN.low - 0.1, 0.3).w.over).toBe(0);
	});
	it('stands on level ground, clear of walls and trees', () => {
		const { x, z } = STILL;
		for (const [a, b] of [[0.45, 0], [-0.45, 0], [0, 0.45], [0, -0.45]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
		expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.6 && Math.abs(z - w.z) < w.d / 2 + 0.6))).toBe(false);
		expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.5)).toBe(true);
	});
});
