import { describe, it, expect } from 'vitest';
import { findTilePath } from './path';

const noBlocks = () => false;

describe('findTilePath', () => {
	it('returns empty when already at target', () => {
		expect(findTilePath({ x: 2, y: 2 }, { x: 2, y: 2 }, noBlocks)).toEqual(
			[],
		);
	});

	it('returns empty when target is blocked', () => {
		const blocked = (x: number, y: number) => x === 3 && y === 0;
		expect(findTilePath({ x: 0, y: 0 }, { x: 3, y: 0 }, blocked)).toEqual(
			[],
		);
	});

	it('walks a straight line excluding the origin', () => {
		const path = findTilePath({ x: 0, y: 0 }, { x: 3, y: 0 }, noBlocks);
		expect(path).toEqual([
			{ x: 1, y: 0 },
			{ x: 2, y: 0 },
			{ x: 3, y: 0 },
		]);
	});

	it('routes around a wall', () => {
		const blocked = (x: number, y: number) => x === 1 && y <= 2;
		const path = findTilePath({ x: 0, y: 0 }, { x: 2, y: 0 }, blocked);
		expect(path.length).toBeGreaterThan(2);
		expect(path[path.length - 1]).toEqual({ x: 2, y: 0 });
		expect(path.every((t) => !(t.x === 1 && t.y <= 2))).toBe(true);
	});

	it('returns empty when unreachable', () => {
		const blocked = (x: number) => x === 1;
		expect(findTilePath({ x: 0, y: 0 }, { x: 2, y: 0 }, blocked)).toEqual(
			[],
		);
	});
});
