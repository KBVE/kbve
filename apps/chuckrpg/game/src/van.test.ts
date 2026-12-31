import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Van } from './van';

const open = { ground: { struck: () => null } } as never;
const shut = { ground: { struck: () => ({}) } } as never;
const walks = (van: Van, by: number, n = 90) => {
	const foot = new Vector3();
	let to: Vector3 | null = null;
	for (let i = 0; i < n; i++) to = van.place(1 / 60, foot.add(new Vector3(0, 0, -by / 60)));
	return { foot, to };
};

describe('a place before the player', () => {
	it('is ahead of one who walks and to the side it was given, the way they go', () => {
		for (const side of [1.8, -1.6]) {
			const { foot, to } = walks(new Van(open, 2.6, side), 3);
			expect(to!.clone().sub(foot).toArray().map((v) => +v.toFixed(3) || 0)).toEqual([side, 0, -2.6]);
		}
	});

	it('is none while they stand, where a wall is in the way, or when they were put elsewhere', () => {
		expect(walks(new Van(open, 2.6, 1.8), 0).to).toBeNull();
		expect(walks(new Van(shut, 2.6, 1.8), 3).to).toBeNull();
		const van = new Van(open, 2.6, 1.8);
		walks(van, 3);
		expect(van.place(1 / 60, new Vector3(50, 0, 0))).toBeNull();
	});

	it('is gone to faster the further off one is, set out for from no nearer than a step, and then kept at their pace', () => {
		const van = new Van(open, 2.6, 1.8);
		walks(van, 3);
		const [here, by] = [new Vector3(), (x: number, coming = false) => van.keeps(here, new Vector3(x, 0, 0), coming)];
		expect(by(1)).toBe(0);
		expect(by(0.4, true)).toBeCloseTo(3, 1);
		expect(by(0.1, true)).toBeLessThan(2.8);
		expect(by(4)).toBeGreaterThan(by(2));
	});
});
