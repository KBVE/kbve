import { describe, expect, it } from 'vitest';
import { carried, ROOM, settled, type Good } from './household';

describe('household', () => {
	it('lays each piece apart, saying which of those given it is', () => {
		const goods: Good[] = [
			['table', 0, 0, 0, 0, 1],
			['stool', 0.1, 0, 0, 0, 1],
			['jug', 0.2, 0.75, 0.1, 0, 1],
		];
		const now = settled(goods);
		expect(now).toHaveLength(3);
		expect(now[0]).toEqual(goods[0]);
		// The stool is shoved off the table, and the jug set on the table's own top.
		expect(Math.hypot(now[1]![1] - 0.1, now[1]![3])).toBeGreaterThan(0);
		expect(now[2]![2]).toBeCloseTo(ROOM.table!.h);
	});

	it('carries what was set on a piece with it, on its top, and drops it with it', () => {
		const goods: Good[] = [
			['table', 0, 0, 0, 0, 1],
			['stool', 0.3, 0, 0.1, 0, 1],
		];
		const now = settled(goods);
		const moved = now[1]!;
		expect(moved[1] !== 0.3 || moved[3] !== 0.1).toBe(true);
		const room = ROOM.stool!;
		// Something set off the side of the template's stool, which was wider than this one.
		const set = { on: 1, top: 0.45, x: 0.3 + 0.4, z: 0.1, half: 0.05 };
		const by = carried(goods, now, set)!;
		const [x, y, z] = [set.x + by[0], set.top + by[1], set.z + by[2]];
		expect(y).toBeCloseTo(moved[2] + room.h);
		expect(Math.abs(x - moved[1])).toBeLessThanOrEqual(room.long / 2 - set.half + 1e-9);
		expect(Math.abs(z - moved[3])).toBeLessThanOrEqual(room.w / 2 - set.half + 1e-9);
		expect(carried(goods, [now[0], null], set)).toBeNull();
	});
});
