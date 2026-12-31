import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { side } from './side';

const eye = new Vector3(0, 1.62, 0);
const at = (x: number, z: number) => new Vector3(x, 1.15, z);
/** Looking down at something `x` to the right of straight ahead, at knee height. */
const toward = (x: number, z = -1.3) => new Vector3(x, 0.5, z).sub(eye).normalize();

describe('the side someone is struck from', () => {
	it('is the one their leg is seen on', () => {
		expect(side(eye, toward(-0.1), [at(0, -1.3)])).toBe('left');
		expect(side(eye, toward(0.1), [at(0, -1.3)])).toBe('right');
		expect(side(eye, toward(0.01), [at(0, -1.3)])).toBeNull();
	});

	it('is the same whichever way the view is turned', () => {
		const up = new Vector3(0, 1, 0);
		for (const yaw of [1, 2.5, -2]) expect(side(eye, toward(-0.1).applyAxisAngle(up, yaw), [at(0, -1.3).applyAxisAngle(up, yaw)])).toBe('left');
	});

	it('is of whoever is looked at, and of nobody out of reach or behind', () => {
		expect(side(eye, toward(-0.1), [at(0.5, -1.3), at(-0.2, -1.3)])).toBe('right');
		expect(side(eye, toward(-0.1), [at(0, -4)])).toBeNull();
		expect(side(eye, toward(-0.1), [at(0, 1)])).toBeNull();
		expect(side(eye, toward(-0.1), [])).toBeNull();
	});
});
