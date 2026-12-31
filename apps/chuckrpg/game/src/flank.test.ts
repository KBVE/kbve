import { expect, it } from 'vitest';
import { beside, flank, type Footing } from './walker';

const open = () => {
	const seen = { times: 0, wall: Infinity };
	const ground = { ground: () => 0, struck: () => null, collide: (at: { x: number }) => void (seen.times++, (at.x = Math.min(at.x, seen.wall))) } as unknown as Footing;
	return { seen, ground };
};

it('the place beside one who stands still is looked for once, and that beside one who walks is never far out', () => {
	const { seen, ground } = open();
	const by = flank(ground);
	const at = { x: 0, y: 0, z: 0 };
	expect(by(at, 1, true, 5)).toEqual(beside(ground, at, 1, true));
	seen.times = 0;
	for (let i = 0; i < 20; i++) by(at, 1, true, 5 + i / 100);
	expect(seen.times).toBe(0);
	for (let i = 0; i < 500; i++) {
		at.x += 0.034;
		const yaw = 1 + i / 90;
		for (const right of [true, false]) {
			const [had, now] = [by(at, yaw, right, 6 + i / 120), beside(ground, at, yaw, right)];
			expect(Math.hypot(had.x - now.x, had.z - now.z)).toBeLessThan(0.17);
		}
	}
});

it('it is looked for again before long, as a door may have shut, and at once on another floor', () => {
	const { seen, ground } = open();
	const by = flank(ground);
	const at = { x: 0, y: 0, z: 0 };
	expect(by(at, 0, true, 1).x).toBeCloseTo(0.9);
	seen.wall = 0.2;
	expect(by(at, 0, true, 1.3).x).toBeCloseTo(0.2);
	seen.times = 0;
	by({ ...at, y: 3 }, 0, true, 1.31);
	expect(seen.times).toBeGreaterThan(0);
});
