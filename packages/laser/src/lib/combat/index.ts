import type { TileXY } from '../tile/path';

export const AttackShape = {
	Adjacent: 0,
	Line: 1,
	Aoe: 2,
} as const;
export type AttackShape = (typeof AttackShape)[keyof typeof AttackShape];

export const MELEE_RANGE = 1;

export const BOW_RANGE = 8;

function chebyshev(a: TileXY, b: TileXY): number {
	return Math.max(Math.abs(a.x - b.x), Math.abs(a.y - b.y));
}

export function inRangeAdjacent(a: TileXY, b: TileXY, range: number): boolean {
	return chebyshev(a, b) <= range;
}

export function lineCast(
	origin: TileXY,
	target: TileXY,
	maxRange: number,
	isBlocked: (t: TileXY) => boolean,
): TileXY[] {
	const out: TileXY[] = [];
	let x = origin.x;
	let y = origin.y;
	const dx = Math.abs(target.x - x);
	const dy = -Math.abs(target.y - y);
	const sx = x < target.x ? 1 : -1;
	const sy = y < target.y ? 1 : -1;
	let err = dx + dy;
	let steps = 0;
	for (;;) {
		if (x === target.x && y === target.y) break;
		const e2 = 2 * err;
		if (e2 >= dy) {
			err += dy;
			x += sx;
		}
		if (e2 <= dx) {
			err += dx;
			y += sy;
		}
		steps++;
		const t = { x, y };
		out.push(t);
		if (isBlocked(t) || steps >= maxRange) break;
	}
	return out;
}

export function aoeTiles(center: TileXY, radius: number): TileXY[] {
	const out: TileXY[] = [];
	for (let dy = -radius; dy <= radius; dy++) {
		for (let dx = -radius; dx <= radius; dx++) {
			out.push({ x: center.x + dx, y: center.y + dy });
		}
	}
	return out;
}
