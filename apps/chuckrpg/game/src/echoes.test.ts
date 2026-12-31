import { describe, expect, it } from 'vitest';
import { Echo, HEARS, RING, STONES, stoneAt } from './echoes';
import { HAMLET, ground, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Someone who touches what they saw lit, or forgets the last of it. */
const answers = (seed: number, minds: number) => {
	const e = new Echo(HEARS, 0, dice(seed));
	let [seen, was, t]: [number[], number | null, number] = [[], null, 0];
	for (; t < 120 && !e.finished && !e.spoiled; t += DT) {
		e.step(DT);
		if (e.lit !== was && e.lit !== null) seen.push(e.lit);
		was = e.lit;
		if (e.answered === null) continue;
		const how = e.touch(e.answered < minds ? seen[e.answered] : (seen[e.answered] + 1) % STONES);
		if (how !== 'right') seen = [];
	}
	return { e, t };
};

describe('the ring of stones', () => {
	it('is answered by whoever touches what was lit, in that order', () => {
		for (let seed = 1; seed < 30; seed++) {
			const { e, t } = answers(seed, 99);
			expect([e.spotless, t < 40], String(seed)).toEqual([true, true]);
		}
	});
	it('falls silent for whoever minds no more than four', () => {
		expect(answers(3, 4).e.spoiled).toBe(true);
	});
	it('never calls one stone twice running, and hears nothing while it calls', () => {
		for (let seed = 1; seed < 30; seed++) {
			const e = new Echo(HEARS, 0, dice(seed));
			expect(e.calls.every((c, k) => c !== e.calls[k - 1])).toBe(true);
			expect(e.touch(e.calls[0])).toBeNull();
		}
	});
	it('stands on level ground, clear of walls and trees', () => {
		for (let k = 0; k < STONES; k++) {
			const s = stoneAt(k);
			const [x, z] = [RING.x + s.x * Math.cos(RING.yaw) + s.z * Math.sin(RING.yaw), RING.z - s.x * Math.sin(RING.yaw) + s.z * Math.cos(RING.yaw)];
			expect(Math.abs(ground({ x, z }) - ground(RING))).toBeLessThan(0.15);
			expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.4 && Math.abs(z - w.z) < w.d / 2 + 0.4))).toBe(false);
			expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 0.9)).toBe(true);
		}
	});
});
