import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { faced, stations } from './benches';
import { HAMLET, floor, indoors } from './valley';

describe('the places to cook and brew', () => {
	const all = stations();
	it('are none of them out of doors, over the floor, and one quern and one physick table at least', () => {
		expect(all.filter((s) => s.kind === 'hearth').length).toBeGreaterThan(3);
		for (const kind of ['quern', 'physick'] as const) expect(all.some((s) => s.kind === kind)).toBe(true);
		for (const { house, at, kind } of all) {
			expect(indoors(house, at.x, at.z), `${kind} in ${HAMLET[house].house}`).not.toBe(false);
			expect(at.y - floor(house)).toBeGreaterThan(-0.4);
			expect(at.y - floor(house)).toBeLessThan(1.4);
		}
	});

	it('are worked at by whoever looks at them from near', () => {
		for (const s of all) {
			const eye = s.at.clone().add(new Vector3(1, 1, 0));
			const look = s.at.clone().sub(eye).normalize();
			expect(faced(all, eye, look, 2.3)).toBe(s);
			expect(faced(all, eye, look.negate(), 2.3)).toBeNull();
		}
	});
});
