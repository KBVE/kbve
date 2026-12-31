import { describe, expect, it } from 'vitest';
import { BETS, CUPS, Cups, TABLE } from './cups';
import { HAMLET, ground, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const plays = (seed: number, picks: (c: Cups, was: number) => number) => {
	const c = new Cups(BETS, 0, dice(seed));
	let [t, was] = [0, 0];
	for (; t < 120 && !c.finished && !c.spoiled; t += DT) {
		if (c.how === 'shows') was = c.under;
		c.step(DT);
		if (c.how === 'asks') c.lifts(picks(c, was));
	}
	return { c, t };
};

describe('three cups and a pea', () => {
	it('are won by an eye that follows, in half a minute', () => {
		for (let seed = 1; seed < 20; seed++) {
			const { c, t } = plays(seed, (c) => c.under);
			expect([c.spotless, t < 30], String(seed)).toEqual([true, true]);
		}
	});
	it('are mostly lost by whoever does not look', () => {
		let won = 0;
		for (let seed = 1; seed < 60; seed++) won += Number(plays(seed, () => 1).c.finished);
		expect(won).toBeLessThan(26);
	});
	it('always change places with one another, and keep the pea', () => {
		const c = new Cups(BETS, 0, dice(9));
		for (let k = 0; k < 2000 && c.how !== 'asks'; k++) {
			c.step(DT);
			expect(c.swap[0]).not.toBe(c.swap[1]);
			expect([...c.at].sort()).toEqual(Array.from({ length: CUPS }, (_, n) => n));
		}
		expect(c.lifts(7)).toBeNull();
	});
	it('are played on level ground, clear of walls and trees', () => {
		const { x, z } = TABLE;
		for (const [a, b] of [[0.35, 0], [-0.35, 0], [0, 0.35], [0, -0.35]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
		expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.4 && Math.abs(z - w.z) < w.d / 2 + 0.4))).toBe(false);
		expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.5)).toBe(true);
	});
});
