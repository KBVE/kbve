import { expect, it } from 'vitest';
import { BOSS, CORNER, EDGE, SHADES } from './frame';

it('has a shade for each line of its edge, and ornaments with rows all as long', () => {
	expect(SHADES).toHaveLength(EDGE);
	for (const art of [CORNER, BOSS]) expect(new Set(art.map((row) => row.length)).size).toBe(1);
	expect([CORNER.length, CORNER[0].length]).toEqual([11, 11]);
});
