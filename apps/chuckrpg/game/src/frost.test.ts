import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Crystals, out } from './frost';

describe('ice out of the ground', () => {
	it('shoots up, stands whole and is gone when its time is', () => {
		expect([out(0, 2), out(2, 2), out(5, 2)]).toEqual([0, 0, 0]);
		expect(out(1, 2)).toBe(1);
		expect(out(1.9, 2)).toBeLessThan(0.2);
	});

	it('waits to come, faces outward, and leaves nothing to draw', () => {
		const ice = new Crystals();
		ice.grow(new Vector3(3, 0, 0), new Vector3(0, 1, 0), 0.8, 0.1, 0.2, 1);
		ice.update(0.1);
		const at = ice.mesh.geometry.getAttribute('position');
		expect(at.getY(7)).toBe(0);
		for (let i = 0; i < 5; i++) ice.update(0.1);
		const [p, n] = [new Vector3(), new Vector3()];
		for (let k = 0; k < 36; k++) {
			p.fromBufferAttribute(at, k).sub(new Vector3(3, 0, 0));
			n.fromBufferAttribute(ice.mesh.geometry.getAttribute('normal'), k);
			if (p.y < 0.6) expect(p.setY(0).dot(n)).toBeGreaterThan(0);
		}
		for (let i = 0; i < 12; i++) ice.update(0.1);
		expect(ice.mesh.visible).toBe(false);
	});
});
