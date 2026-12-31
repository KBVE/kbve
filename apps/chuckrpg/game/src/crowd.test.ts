import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { core, crowd } from './systems/crowd';
import { GIRTH } from './foe';
import { clears } from './walker';

const man = (x: number, z: number) => ({ at: new Vector3(x, 0, z), r: 0.25, weight: 1 });
const horse = (x: number, z: number) => ({ at: new Vector3(x, 0, z), r: 0.4, weight: 6, long: 0.7, yaw: 0 });

describe('what takes up room', () => {
	it('is as long as a horse along it, and only as wide as one across it', () => {
		const h = horse(0, 0);
		expect(core(h, { x: 0, z: 5 }).z).toBeCloseTo(0.7);
		expect(core(h, { x: 0, z: -5 }).z).toBeCloseTo(-0.7);
		expect(core(h, { x: 3, z: 0.2 })).toEqual(new Vector3(0, 0, 0.2));
	});

	it('pushes those in each other apart, the lighter the further', () => {
		const [h, m] = [horse(0, 0), man(0.3, 0.6)];
		crowd([h, m]);
		const gap = Math.hypot(m.at.x - core(h, m.at).x, m.at.z - core(h, m.at).z);
		expect(gap).toBeCloseTo(0.65, 5);
		expect(h.at.length()).toBeLessThan(0.1);
		expect(m.at.x - 0.3).toBeGreaterThan(0.3);
		const [a, b] = [man(0, 0), man(0.1, 0)];
		crowd([a, b]);
		expect([a.at.x, b.at.x].map((x) => +x.toFixed(3))).toEqual([-0.2, 0.3]);
	});

	it('leaves alone what is clear, or a storey apart', () => {
		const [a, b, c] = [man(0, 0), man(0.6, 0), man(0, 0)];
		c.at.y = 3;
		crowd([a, b, c]);
		expect([a.at.x, b.at.x, c.at.x]).toEqual([0, 0.6, 0]);
	});
});

describe('two players', () => {
	/** Each is moved on their own page, where the other is a body. */
	const meet = (a: { x: number; z: number }, b: { x: number; z: number }, go: number, frames: number) => {
		let least = Infinity;
		for (let f = 0; f < frames; f++) {
			const was = { ...a };
			a.x += go;
			clears(a, { ...b, r: GIRTH - (go ? 0.12 : 0) });
			clears(b, { ...was, r: GIRTH });
			if (f > 2) least = Math.min(least, Math.hypot(a.x - b.x, a.z - b.z));
		}
		return least;
	};

	it('do not walk through each other, and one who stands is walked aside', () => {
		const [a, b] = [{ x: -2, z: 0 }, { x: 0, z: 0 }];
		expect(meet(a, b, 0.05, 200)).toBeGreaterThan(0.4);
		expect(b.x).toBeGreaterThan(3);
	});

	it('come apart from the very same place', () => {
		expect(meet({ x: 1, z: 1 }, { x: 1, z: 1 }, 0, 10)).toBeGreaterThan(0.5);
	});
});
