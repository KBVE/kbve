import { Vector3 } from 'three';
import type { Spot } from '../bird';
import { CELL } from '../dungeon';
import type { Land } from '../spider';
import type { Warren } from '../warren';

/** How often the way ahead is looked at, and the highest step on it, in metres. */
const EVERY = 0.4;
export const STEP = 0.12;

/** What a small animal knows of a level, `girth` from its middle to a wall and `high` there, in metres: it stays off stairs, out of water and away from the lift. */
export function floor(warren: Pick<Warren, 'footing' | 'open' | 'stair' | 'lift' | 'wade'>, girth: number, high: number): Omit<Land, 'clear' | 'sees' | 'step' | 'toward'> & { dry(x: number, z: number, y: number): boolean } {
	const { footing } = warren;
	const [at, from, to] = [new Vector3(), new Vector3(), new Vector3()];
	const ground = (x: number, z: number) => footing.ground(at.set(x, 0, z), 0, 0);
	const dry = (x: number, z: number, y: number) => {
		const [cx, cz] = [Math.floor(x / CELL), Math.floor(z / CELL)];
		if (!warren.open(cx, cz) || warren.stair(cx, cz) || warren.lift(cx, cz) || warren.wade({ x, z }) > 0) return false;
		if (Math.abs(ground(x, z) - y) > STEP) return false;
		at.set(x, y, z);
		footing.collide(at, girth, y);
		return Math.abs(at.x - x) + Math.abs(at.z - z) < 1e-6;
	};
	return {
		ground,
		dry,
		reach(a, way, far) {
			const [dx, dz] = [Math.sin(way), Math.cos(way)];
			from.set(a.x, a.y + high, a.z);
			to.set(a.x + dx * far, a.y + high, a.z + dz * far);
			const met = footing.struck(from, to);
			const free = met ? Math.max(0, Math.hypot(met.at.x - a.x, met.at.z - a.z) - girth) : far;
			let last: Spot = { x: a.x, y: a.y, z: a.z };
			const steps = Math.ceil(free / EVERY);
			for (let i = 1; i <= steps; i++) {
				const d = (free * i) / steps;
				const [x, z] = [a.x + dx * d, a.z + dz * d];
				if (!dry(x, z, last.y)) break;
				last = { x, y: ground(x, z), z };
			}
			return last;
		},
	};
}
