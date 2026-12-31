import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { WEBS, aimed, middle, on, spin } from './cobweb';
import { OPEN } from './doorway';
import { BARROWS, base } from './valley';

describe('cobwebs', () => {
	it('hang in the top corners of the doorways, held at the stone and bellied between', () => {
		expect(WEBS.length).toBeGreaterThan(BARROWS.length);
		for (const w of WEBS) {
			const jamb = on(w, 0, 1);
			const lintel = on(w, Math.PI / 2, 1);
			expect(jamb.y).toBeLessThan(w.corner.y - 0.05);
			expect(Math.abs(lintel.y - w.corner.y)).toBeLessThan(1e-6);
			expect(lintel.distanceTo(w.corner)).toBeLessThan(OPEN.w / 2);
			expect(Math.abs(on(w, Math.PI / 4, 1).clone().sub(w.corner).dot(w.out))).toBeGreaterThan(0.005);
		}
	});

	it('is made of a few faces, which shrink to the corner as it is torn down', () => {
		const [w] = WEBS;
		const whole = spin(w).getAttribute('position');
		expect(whole.count).toBeLessThan(50);
		const torn = spin(w, 0).getAttribute('position');
		for (let i = 0; i < torn.count; i++) expect(new Vector3().fromBufferAttribute(torn, i).distanceTo(w.corner)).toBeLessThan(1e-6);
	});

	it('is the one in view and reach, and none past it or when it is down', () => {
		const w = WEBS[0];
		const at = middle(w);
		const eye = at.clone().addScaledVector(w.out, 1.5).setY(at.y - 0.2);
		const look = at.clone().sub(eye).normalize();
		expect(aimed(eye, look, WEBS, 2.1)).toBe(0);
		expect(aimed(eye, look, WEBS, 1)).toBeNull();
		expect(aimed(eye, look, WEBS, 2.1, (i) => i !== 0)).toBeNull();
		expect(aimed(eye, look.clone().negate(), WEBS, 2.1)).toBeNull();
		expect(at.y).toBeGreaterThan(base(BARROWS[0]));
	});
});
