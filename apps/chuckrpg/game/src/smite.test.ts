import { Vector3 } from 'three';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Struck, type Game } from './game';
import { rig } from './rig.fixture';
import { Held } from './smite';
import { Spider } from './spider';
import type { Target } from './target';

const model = await rig('spider');
afterEach(() => void (Struck.length = 0));

describe('the cold', () => {
	const goes = (at: Vector3, way: number, far: number) => ({ x: at.x + Math.sin(way) * far, y: 0, z: at.z + Math.cos(way) * far });
	const spider = (roof: number | null = null) => (Struck[1] = new Spider(model.body(), model.clips, { ground: () => 0, reach: goes, step: goes, toward: (_: Vector3, to: Vector3) => to, clear: () => true, sees: () => true } as never, roof));
	const held = new Held({ burning: { quench: vi.fn() }, fray: null } as unknown as Game);
	const run = (s: Target, seconds: number, prey: Vector3) => {
		let bites = 0;
		for (let t = 0; t < seconds; t += 1 / 60) {
			bites += +!!(s as Spider).update(1 / 60, prey);
			held.update(1 / 60);
		}
		return bites;
	};
	it('holds a cave spider where it is, and then lets it go', () => {
		const s = spider();
		s.hit(new Vector3(1, 0, 0));
		held.hold(1, 3);
		expect(run(s, 2.9, new Vector3(0, 0, 3))).toBe(0);
		expect(s.at.length()).toBeLessThan(0.2);
		expect(run(s, 4, new Vector3(0, 0, 3))).toBeGreaterThan(0);
	});

	it('holds one that hangs up there, and it falls once it is let go', () => {
		const s = spider(3.4);
		s.hit(new Vector3(1, 0, 0));
		held.hold(1, 3);
		run(s, 2.9, new Vector3(0, 0, 1));
		expect(s.at.y).toBe(3.4);
		run(s, 1.5, new Vector3(0, 0, 1));
		expect(s.at.y).toBe(0);
	});

	it('lets one that is falling fall, and holds it on the floor for what is left', () => {
		const s = spider(3.4);
		const prey = new Vector3(0, 0, 3);
		s.hit(new Vector3(1, 0, 0));
		run(s, 0.2, prey);
		expect(s.at.y).toBeLessThan(3.4);
		held.hold(1, 3);
		for (let i = 0; i < 60 && s.at.y; i++) run(s, 0.01, prey);
		const there = s.at.clone();
		expect(there.y).toBe(0);
		expect(run(s, 2, prey)).toBe(0);
		expect(s.at.distanceTo(there)).toBe(0);
		expect(run(s, 4, prey)).toBeGreaterThan(0);
	});
});
