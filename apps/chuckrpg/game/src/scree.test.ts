import { describe, expect, it } from 'vitest';
import { DEEP, JAMB, OPEN } from './doorway';
import { Builder } from './room';
import { scree, stone, strewn } from './scree';
import { BARROWS, FRONT, height } from './valley';

describe('scree', () => {
	it('lies before the front, none where the door swings or in a jamb', () => {
		for (const salt of [3, 10, 17]) {
			const all = strewn(salt);
			expect(all.length).toBeGreaterThan(60);
			for (const { ahead, side, size } of all) {
				const half = size * 0.7;
				expect(Math.abs(side) - half > OPEN.w / 2 + JAMB || ahead - half > DEEP).toBe(true);
				expect(ahead).toBeGreaterThan(-0.8);
				expect(Math.abs(side)).toBeLessThan(FRONT.w / 2 + 2.6 + ahead * 0.4);
			}
		}
	});

	it('sits on the ground, its feet a little in it', () => {
		const b = BARROWS[0];
		const stones = new Builder();
		strewn(3).forEach(({ ahead, side, size }, i) => stone(stones, b.x + b.dx * ahead + b.dz * side, b.z + b.dz * ahead - b.dx * side, size, i, (k) => ((i * 7 + k * 13) % 17) / 17));
		const at = stones.build().getAttribute('position');
		for (let i = 0; i < at.count; i++) {
			const ground = height(at.getX(i), at.getZ(i));
			expect(at.getY(i)).toBeGreaterThan(ground - 0.05);
			expect(at.getY(i)).toBeLessThan(ground + 0.3);
		}
	});

	it('has ferns, toadstools and roots over and about the door as well, and few enough faces', () => {
		const all = scree(BARROWS[0], 3).getAttribute('position').count;
		expect(all).toBeGreaterThan(3000);
		expect(all).toBeLessThan(12000);
	});
});
