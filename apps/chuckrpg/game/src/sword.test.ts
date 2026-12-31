import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { sword } from './sword';

describe('the sword', () => {
	const g = sword();
	const corner = (name: string, i: number) => new Vector3().fromBufferAttribute(g.getAttribute(name) as never, i);

	it('is cheap, and every corner is a number', () => {
		expect(g.getAttribute('position').count / 3).toBeLessThan(500);
		for (const name of ['position', 'normal', 'uv']) expect(Array.from(g.getAttribute(name).array).every(Number.isFinite)).toBe(true);
	});

	it('faces outward, or the blade would be drawn inside out', () => {
		for (let i = 0; i < g.getAttribute('position').count; i += 3) {
			const [a, b, c] = [0, 1, 2].map((k) => corner('position', i + k));
			const face = b.clone().sub(a).cross(c.clone().sub(a));
			if (face.length() < 1e-9) continue;
			expect(face.dot(corner('normal', i))).toBeGreaterThan(0);
			const middle = a.add(b).add(c).divideScalar(3);
			// The blade and grip stand on the Y axis; the guard lies along Z, through y = 0.06.
			const guard = Math.abs(middle.z) > 0.03;
			if (!guard && middle.y < 0.08 && middle.y > 0.04) continue;
			const out = guard ? new Vector3(middle.x, middle.y - 0.06, 0) : new Vector3(middle.x, 0, middle.z);
			expect(corner('normal', i).dot(out)).toBeGreaterThanOrEqual(-1e-6);
		}
	});
});
