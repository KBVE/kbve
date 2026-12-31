import { describe, expect, it } from 'vitest';
import { dice } from '../dungeon';
import { flooded, footing, road } from '../valley';
import { Vector3 } from 'three';
import { spot } from './birds';

describe('where robins come down', () => {
	const d = dice(11);
	const all = Array.from({ length: 60 }, (_, i) => {
		const z = -60 + i * 2;
		return { about: { x: road(z), z }, at: spot({ x: road(z), z }, [9, 24], () => d(4096) / 4096) };
	});
	it('is on the bare road, clear of what is built and of water', () => {
		for (const { at } of all) {
			expect(Math.abs(at.x - road(at.z))).toBeLessThanOrEqual(1.5);
			expect(flooded(at.x, at.z)).toBe(0);
			const p = new Vector3(at.x, at.y, at.z);
			footing.collide(p, 0.1);
			expect(Math.hypot(p.x - at.x, p.z - at.z)).toBeLessThan(1e-6);
		}
	});
	it('is as near and as far as was asked', () => {
		for (const { about, at } of all) {
			const far = Math.hypot(at.x - about.x, at.z - about.z);
			expect(far).toBeGreaterThanOrEqual(9);
			expect(far).toBeLessThanOrEqual(24);
		}
	});
});
