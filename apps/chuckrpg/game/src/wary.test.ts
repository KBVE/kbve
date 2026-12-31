import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CLEAR, Wary, type Blaze } from './wary';

const DT = 1 / 60;
/** Burns by the wall of a corridor that runs along z. */
const fern: Blaze = { at: { x: 0.2, z: 0 }, out: { x: 1, z: 0 } };

/** Walks from one place towards another for a while, and says how near the fires that went, and for how long in them. */
function walk(fires: Blaze[], roll: number, from: Vector3, to: Vector3, seconds = 6) {
	const wary = new Wary(() => fires, () => roll, (_, p) => p.x > 0 && p.x < 2.4);
	const me = {};
	const at = from.clone();
	let [near, within, back] = [Infinity, 0, 0];
	let was: Vector3 | null = null;
	for (let i = 0; i < seconds / DT; i++) {
		const off = to.clone().sub(at);
		const way = wary.step(me, DT, at, off.length() > 0.05 ? off.normalize() : null);
		if (way) at.addScaledVector(way, 1.9 * DT);
		if (way && was && way.dot(was) < 0) back++;
		was = way;
		const far = Math.min(...fires.map((f) => Math.hypot(at.x - f.at.x, at.z - f.at.z)));
		near = Math.min(near, far);
		if (far < CLEAR - 0.02) within += DT;
	}
	return { at, near, within, back };
}
const v = (x: number, z: number) => new Vector3(x, 0, z);

describe('someone who walks by a fire', () => {
	it('goes round it by the open side', () => {
		for (const x of [0.3, 0.6, 1]) {
			const r = walk([fern], 0.99, v(x, -3), v(x, 3));
			expect(r.near).toBeGreaterThan(CLEAR - 0.02);
			expect(r.at.distanceTo(v(x, 3))).toBeLessThan(0.1);
			expect(r.back).toBe(0);
		}
	});

	it('may not see it, and is through it', () => {
		const r = walk([fern], 0, v(0.3, -3), v(0.3, 3));
		expect(r.near).toBeLessThan(0.2);
		expect(r.at.z).toBeGreaterThan(2.9);
	});

	it('gets out when it feels it, though it wants to stand there', () => {
		const r = walk([fern], 0, v(0.5, -2), v(0.5, 0));
		expect(r.within).toBeGreaterThan(0.4);
		expect(r.within).toBeLessThan(1);
	});

	it('steps out of one lit under it', () => {
		const r = walk([fern], 0.99, v(0.4, 0), v(0.4, 0), 2);
		expect(r.within).toBeLessThan(0.6);
	});

	it('waits before one that whom it is after stands in, without shaking', () => {
		const r = walk([fern], 0.99, v(2.2, 0), v(0.3, 0));
		expect(r.near).toBeGreaterThan(CLEAR - 0.02);
		expect(r.back).toBeLessThan(3);
	});

	it('goes between two, and waits where they leave no way', () => {
		const other: Blaze = { at: { x: 2.2, z: 0 }, out: { x: -1, z: 0 } };
		expect(walk([fern, other], 0.99, v(0.5, -3), v(0.5, 3)).at.z).toBeGreaterThan(2.9);
		const shut = walk([fern, other, { at: { x: 1.2, z: 0 }, out: { x: 0, z: -1 } }], 0.99, v(1.2, -3), v(1.2, 3));
		expect(shut.near).toBeGreaterThan(CLEAR - 0.02);
		expect(shut.at.z).toBeLessThan(0);
	});
});
