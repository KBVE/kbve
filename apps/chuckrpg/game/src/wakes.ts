import type { Game } from './game';
import { AWAY } from './ranges';
import { ALTAR, ground } from './valley';

/** How far before the valley's altar the dead come back, in metres: within reach of a prayer. */
const BEFORE = 1.4;

/** Where the dead come back: where they prayed last, or in the valley by the altar there. */
export function wakes({ outside, warren }: Pick<Game, 'outside' | 'warren'>): { x: number; y: number; z: number } {
	if (!outside) return { ...warren.start, y: 0 };
	const at = { x: ALTAR.x, z: ALTAR.z + BEFORE };
	return { ...at, y: ground(at) };
}

/** How far from the middle the zone lets anyone go, in metres, as `reach` in sim/src/ground.rs. */
export const REACH = 764;

/** Where in the valley a save goes on: where it was left, or by the altar if there is no land there, or none that is shared. */
export function ashore<T extends { x: number; z: number }>(at: T, shared: boolean): T {
	const far = shared ? REACH : AWAY;
	return Math.abs(at.x) <= far && Math.abs(at.z) <= far ? at : { ...at, ...wakes({ outside: true } as Game) };
}
