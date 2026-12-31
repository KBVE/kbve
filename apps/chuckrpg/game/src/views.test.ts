import { describe, expect, it } from 'vitest';
import { KINDS } from './flowers';
import { RISES, SCALE, WAYS, strips, viewed } from './views';

const STEP = (Math.PI * 2) / WAYS;

describe('the pictures of plants further off', () => {
	it('are of the side that is toward the eye, whichever way a plant is turned', () => {
		for (let k = 0; k < WAYS; k++)
			for (const turn of [0, 1.3, 20, 36.9]) {
				const at = turn + (k + 0.1) * STEP;
				expect(viewed(turn, Math.cos(at) * 10, Math.sin(at) * 10, 1.6, 0.5), `${k} ${turn}`).toEqual({ rise: 0, way: k, over: 0 });
			}
	});

	it('go over into the next without a jump', () => {
		let last = 0;
		for (let a = 0; a < Math.PI * 2; a += 0.002) {
			const { way, over } = viewed(0, Math.cos(a), Math.sin(a), 0, 0.5);
			expect(Math.abs((way + over - last + WAYS / 2) % WAYS) - WAYS / 2).toBeLessThan(0.1);
			last = way + over;
		}
	});

	it('are of the height nearest the one a plant is seen from, but for a little that is its own', () => {
		for (const [degrees, rise] of [[-20, 0], [3, 0], [10, 0], [20, 1], [40, 1]]) for (const stray of [0, 0.5, 1]) expect(viewed(0, 10, 0, 10 * Math.tan((degrees * Math.PI) / 180), stray).rise, `${degrees}`).toBe(rise);
		const between = (stray: number) => viewed(0, 10, 0, 10 * Math.tan((15 * Math.PI) / 180), stray).rise;
		expect([between(0.1), between(0.9)]).toEqual([0, 1]);
	});

	it('hold every corner of a shape from every way, with room about it', () => {
		const { all } = strips();
		KINDS.forEach(({ name, at }, k) =>
			RISES.forEach((degrees, n) => {
				const { w, h, low } = all[k * RISES.length + n];
				const [c, s] = [Math.cos((degrees * Math.PI) / 180), Math.sin((degrees * Math.PI) / 180)];
				let [out, least, most] = [0, Infinity, -Infinity];
				for (let way = 0; way < WAYS; way++)
					for (let i = 0; i < at.length; i += 3) {
						const [x, y, z] = [at[i] / 1000, at[i + 1] / 1000, at[i + 2] / 1000];
						const up = y * c - (x * Math.cos(way * STEP) + z * Math.sin(way * STEP)) * s - low;
						[out, least, most] = [Math.max(out, Math.abs(x * Math.sin(way * STEP) - z * Math.cos(way * STEP))), Math.min(least, up), Math.max(most, up)];
					}
				expect(out * SCALE.fine, name).toBeLessThanOrEqual(w / 2 - SCALE.free);
				expect(least, name).toBeGreaterThan(-1e-9);
				expect(most * SCALE.fine, name).toBeLessThanOrEqual(h - SCALE.free * 2);
			}),
		);
	});

	it('lie on a page of which none has another\'s place, and which takes under 12 MB', () => {
		const { all, high } = strips();
		all.forEach((a, i) => {
			for (const v of [a.x, a.y, a.w, a.h]) expect(v % 8).toBe(0);
			expect(a.x + a.w * WAYS).toBeLessThanOrEqual(SCALE.wide);
			expect(a.y + a.h).toBeLessThanOrEqual(high);
			for (const b of all.slice(i + 1)) expect(a.x + a.w * WAYS <= b.x || b.x + b.w * WAYS <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y).toBe(true);
		});
		expect((SCALE.wide * high * 4 * 4) / 3).toBeLessThan(12e6);
	});
});
