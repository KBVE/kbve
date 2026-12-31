import { describe, expect, it } from 'vitest';
import { GEAR, inks } from './gear';
import { HANGS } from './loot';
import { itemdb } from './rows';

describe('what lies on the floor', () => {
	it('has a shape of its own for every item, small, cheap and about its middle', () => {
		expect(Object.keys(GEAR).sort()).toEqual(Object.keys(itemdb).sort());
		for (const [ref, make] of Object.entries(GEAR)) {
			const g = make();
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			const long = /-staff$|staff-shaft$/.test(ref) ? 0.65 : /sword$|bow$|axe$|hoe$|rod$/.test(ref) ? 0.5 : 0.26;
			for (const v of [...min.toArray(), ...max.toArray()]) expect(Math.abs(v)).toBeLessThan(long);
			expect(Math.abs(min.y + max.y)).toBeLessThan(0.1);
			// Or it would dip into the floor.
			expect(min.y).toBeGreaterThan(-HANGS);
			expect(g.getAttribute('position').count / 3).toBeLessThan(/-kite$/.test(ref) ? 1300 : ref === 'lobster' ? 850 : ref.endsWith('shield') ? 620 : ref.endsWith('-staff') ? 880 : 520);
			expect([...g.getAttribute('uv').array].every((v) => v >= 0 && v <= 1)).toBe(true);
		}
	});

	it('is coloured from one small sheet', () => {
		const { width, height } = inks().image as { width: number; height: number };
		expect(width * height).toBeLessThan(40_000);
	});
});
