import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Rope } from './rope';

const hang = (rope: Rope, from: Vector3, to: Vector3, seconds: number, floor = -100) => {
	for (let t = 0; t < seconds; t += 1 / 60) rope.update(1 / 60, from, to, () => floor);
	return rope;
};

describe('a rope', () => {
	const [from, to] = [new Vector3(0, 2, 0), new Vector3(1, 2, 0)];

	it('sags between its ends when it has slack, and is held at both', () => {
		const rope = hang(new Rope(from, to, 8, 1.3), from, to, 3);
		const low = Math.min(...rope.at.map((p) => p.y));
		expect(low).toBeLessThan(1.8);
		expect(rope.at[0].distanceTo(from)).toBe(0);
		expect(rope.at[7].distanceTo(to)).toBe(0);
	});

	it('comes to rest, and stretches no further than it is long', () => {
		const rope = hang(new Rope(from, to, 8, 1.3), from, to, 6);
		const before = rope.at.map((p) => p.clone());
		hang(rope, from, to, 0.5);
		expect(Math.max(...rope.at.map((p, i) => p.distanceTo(before[i])))).toBeLessThan(0.01);
		const long = rope.at.slice(1).reduce((n, p, i) => n + p.distanceTo(rope.at[i]), 0);
		expect(long).toBeLessThan(1.3 * 1.03);
	});

	it('swings when one end is moved, and lies on the ground rather than through it', () => {
		const rope = hang(new Rope(from, to, 8, 3), from, to, 3, 1.5);
		expect(Math.min(...rope.at.map((p) => p.y))).toBeGreaterThanOrEqual(1.52 - 1e-9);
		const still = rope.at[4].clone();
		hang(rope, from, to.clone().add(new Vector3(0, 0, 0.5)), 0.2, 1.5);
		expect(rope.at[4].distanceTo(still)).toBeGreaterThan(0.02);
	});

	it('is laid out afresh when its ends are carried far off at once', () => {
		const rope = hang(new Rope(from, to, 8, 1.3), from, to, 1);
		const off = new Vector3(50, 0, 0);
		hang(rope, from.clone().add(off), to.clone().add(off), 1 / 60);
		expect(rope.at.every((p) => p.x > 49)).toBe(true);
	});
});
