import { describe, expect, it } from 'vitest';
import BAKED from './ranges.json';
import { AWAY, SIDE, SPACED, TOPS, heights, range, relief, written } from './ranges';
import { PEAKS } from './relief';
import { height, road } from './valley';

describe('the mountains', () => {
	it('are read as they were written', () => {
		expect(heights.length).toBe(SIDE * SIDE);
		expect(written(heights) === BAKED.heights).toBe(true);
		for (const k of [SIDE * 40 + 77, SIDE * 300 + 412]) expect(range((k % SIDE) * SPACED - AWAY, Math.floor(k / SIDE) * SPACED - AWAY)).toBeCloseTo(heights[k], 6);
	});

	it('have a top for every peak, close to where it was meant to be', () => {
		for (const { id, x, z } of PEAKS) expect(Math.hypot(TOPS[id][0] - x, TOPS[id][1] - z), id).toBeLessThanOrEqual(135);
	});

	it('drain: hardly any place in them lies lower than all about it', () => {
		let [pits, all] = [0, 0];
		for (let j = 1; j < SIDE - 1; j++)
			for (let i = 1; i < SIDE - 1; i++) {
				const k = j * SIDE + i;
				if (Math.abs(i * SPACED - AWAY - road(j * SPACED - AWAY)) < 200) continue;
				all++;
				if ([-SIDE - 1, -SIDE, -SIDE + 1, -1, 1, SIDE - 1, SIDE, SIDE + 1].every((to) => heights[k + to] > heights[k])) pits++;
			}
		expect(pits / all).toBeLessThan(0.002);
	});

	it('go over into those beyond without a wall', () => {
		for (let a = -1900; a < 1900; a += 40)
			for (const [x, z, dx, dz] of [[AWAY - 260, a, 1, 0], [-AWAY + 260, a, -1, 0], [a, AWAY - 260, 0, 1], [a, -AWAY + 260, 0, -1]])
				for (let on = 0; on < 236; on += 4) expect(Math.abs(height(x + dx * (on + 4), z + dz * (on + 4)) - height(x + dx * on, z + dz * on)), `${x},${z} ${on}`).toBeLessThan(22);
	});

	it('face the way they slope', () => {
		const faces = relief();
		const k = SIDE * 250 + 340;
		expect(Math.sign(faces[k * 4] - 128)).toBe(Math.sign(heights[k - 1] - heights[k + 1]));
	});
});
