import { describe, expect, it } from 'vitest';
import { BARS, PANS, Panning } from './panning';
import { TARN, flooded, ground, woods } from './valley';

const DT = 1 / 60;
const swirls = (turns: number, r = 0.08, level = 0) => {
	const w = new Panning(PANS, level);
	let t = 0;
	for (; t < 40 && !w.finished && !w.spoiled; t += DT) w.step(DT, { x: Math.cos(t * turns * 6.283) * r, y: Math.sin(t * turns * 6.283) * r });
	return { w, t };
};

describe('panning', () => {
	it('washes for a steady hand, either way round', () => {
		for (const turns of [0.6, 0.9, -0.8]) {
			const { w, t } = swirls(turns);
			expect([w.spotless, t < 12], String(turns)).toEqual([true, true]);
		}
	});
	it('slops over for a hasty one, and washes nothing for a slow or a still one', () => {
		expect(swirls(2.4).w.spoiled).toBe(true);
		expect(swirls(0.2).w.done).toBeLessThan(0.05);
		expect(swirls(0.8, 0.01).w.done).toBe(0);
	});
	it('is done at the edge of the tarn, on dry ground under no tree', () => {
		for (const { x, z } of BARS) {
			expect(flooded(x, z)).toBe(0);
			const r = Math.hypot(x - TARN.x, z - TARN.z);
			const k = (r - 1.8) / r;
			expect(flooded(TARN.x + (x - TARN.x) * k, TARN.z + (z - TARN.z) * k)).toBeGreaterThan(0);
			for (const [a, b] of [[0.35, 0], [-0.35, 0], [0, 0.35]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
			expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.6)).toBe(true);
		}
	});
});
