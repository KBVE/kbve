import { Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Course } from './course';
import type { Aim } from './moves';

const at = (x: number): Aim => ({ at: new Vector3(x, 0, 0), turn: new Quaternion(), curl: 0 });

describe('a course', () => {
	it('goes out to its first place, on between the rest, and back to rest, doing each thing on getting there', () => {
		const did: number[] = [];
		const c = new Course([
			{ long: 1, to: () => at(1), does: () => did.push(1) },
			{ long: 1, to: () => at(3), does: () => did.push(2) },
			{ long: 1 },
		]);
		c.go(0.5);
		expect([c.out, c.aim!.at.x, did]).toEqual([0.5, 1, []]);
		c.go(1);
		expect([c.out, c.aim!.at.x, did]).toEqual([1, 2, [1]]);
		c.go(1);
		expect([c.out, c.aim!.at.x, did]).toEqual([0.5, 3, [1, 2]]);
		expect(c.go(1)).toBe(false);
		expect([c.done, c.out]).toEqual([true, 0]);
	});

	it('does a step another step starts as soon as it begins', () => {
		let first = false;
		const c = new Course([{ long: 0.2, does: () => (first = true) }, { long: 1 }]);
		c.go(0.3);
		expect([first, c.at]).toEqual([true, 1]);
	});
});
