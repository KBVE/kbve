import { describe, expect, it } from 'vitest';
import { CHARS, CLAMP, Charring, VENTS } from './charcoal';
import { HAMLET, ground, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Someone who gets to one hole in so many seconds, and closes those that burn, or all. */
const burns = (seed: number, takes: number, all = false) => {
	const w = new Charring(CHARS, 0, dice(seed));
	let busy = 0;
	for (let t = 0; t < 90 && !w.finished && !w.spoiled; t += DT) {
		w.step(DT);
		busy += DT;
		const k = w.holes.findIndex((h) => h && h.t > 0.4 && (all || h.how === 'burns'));
		if (k >= 0 && busy >= takes) [busy] = [0, w.lays(k)];
	}
	return w;
};

describe('a charcoal clamp', () => {
	it('burns through for whoever closes what smokes blue and lets the steam be', () => {
		for (let seed = 1; seed < 25; seed++) expect(burns(seed, 0.8).spotless, String(seed)).toBe(true);
	});
	it('goes out under whoever covers everything, and up in flames for whoever is slow', () => {
		let [choked, caught] = [0, 0];
		for (let seed = 1; seed < 25; seed++) [choked, caught] = [choked + burns(seed, 0.8, true).flaws, caught + burns(seed, 4).flaws];
		expect(Math.min(choked, caught)).toBeGreaterThan(40);
	});
	it('takes nothing for a sod where no hole is', () => {
		const w = new Charring(CHARS, 0, dice(1));
		expect([w.lays(0), w.flaws, w.holes.length]).toEqual(['nothing', 0, VENTS.length]);
	});
	it('stands on level ground, clear of walls and trees', () => {
		const { r, x, z } = CLAMP;
		for (let a = 0; a < 8; a++) expect(Math.abs(ground({ x: x + r * Math.cos(a * 0.785), z: z + r * Math.sin(a * 0.785) }) - ground({ x, z }))).toBeLessThan(0.12);
		expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 1.4 && Math.abs(z - w.z) < w.d / 2 + 1.4))).toBe(false);
		expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 2)).toBe(true);
	});
});
