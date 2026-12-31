import type { Scene } from 'three';
import type { Spot } from '../dungeon';
import { bulks, Bulk, type Game, type System } from '../game';
import { mere } from '../tarn';
import { TARN, flooded, tarn as level } from '../valley';
import { Rings } from '../water';

/** How far someone goes between two rings, and how near the player must be for any to be seen, in metres. */
const STEP = 0.6;
const NEAR = 60;

/** The rings on it, whoever or whatever makes them. */
export const RINGS = new Rings();

/** The tarn, and rings round whoever wades in it. */
export function tarn(game: Game, scene: Scene): System {
	const { feet } = game;
	scene.add(mere(RINGS));
	const last = new Map<number, Spot>();

	function wades(who: number, { x, y, z }: { x: number; y: number; z: number }, now: number): void {
		if (flooded(x, z) <= 0.02 || y > level()) return void last.delete(who);
		const was = last.get(who);
		if (was && Math.hypot(x - was.x, z - was.z) < STEP) return;
		RINGS.add({ x, z }, now, 1);
		last.set(who, { x, z });
	}

	return (_, now) => {
		if (Math.hypot(feet.x - TARN.x, feet.z - TARN.z) > NEAR) return last.clear();
		wades(-1, feet, now);
		for (const e of bulks(game)) wades(e, Bulk[e].at, now);
	};
}
