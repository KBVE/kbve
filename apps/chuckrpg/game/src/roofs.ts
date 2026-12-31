import MADE from './roofs.json';
import { HAMLET, floor } from './valley';

const { cell, step, none } = MADE;
const HOUSES = MADE.houses as Record<string, { x: number; z: number; rows: string[] }>;

/** How high the top of whatever house stands at a place is, or less than anything where none does: its eaves and all that stands out from it too. */
export function top(x: number, z: number): number {
	let high = -Infinity;
	HAMLET.forEach((s, i) => {
		const { x: x0, z: z0, rows } = HOUSES[s.house];
		const [dx, dz] = [x - s.x, z - s.z];
		if (Math.abs(dx) + Math.abs(dz) > 60) return;
		const [c, n] = [Math.cos(s.yaw), Math.sin(s.yaw)];
		const row = rows[Math.floor((dx * n + dz * c - z0) / cell)];
		const steps = (row?.charCodeAt(Math.floor((dx * c - dz * n - x0) / cell)) || none) - none;
		if (steps) high = Math.max(high, floor(i) + steps * step);
	});
	return high;
}
