import { expect, test } from 'vitest';
import { CELL } from './dungeon';
import { ahead } from './shadow';

test('a torch faces away from the wall it hangs on, whichever wall that is', () => {
	for (const [cx, cz] of [
		[0, 0],
		[-3, 5],
	])
		for (const [x, z] of [
			[1, 0],
			[-1, 0],
			[0, 1],
			[0, -1],
		]) {
			const off = CELL / 2 - 0.15;
			const way = ahead({ x: (cx + 0.5) * CELL - x * off, z: (cz + 0.5) * CELL - z * off });
			expect([way.x, way.z].map(Math.round).map((v) => v + 0)).toEqual([x, z]);
		}
});
