import { Vector3 } from 'three';
import { GIRTH, TALL } from '../foe';
import type { Game } from '../game';
import { ward } from './guard';
import { dents } from './wear';

/** How far one that hits the player throws the view back, in radians. */
const JOLT = 0.08;

/** Where something thrown at the player comes to them between two points, if it does. */
export function comes({ feet, life }: Game, from: Vector3, end: Vector3): Vector3 | null {
	if (life.slips) return null;
	const p = new Vector3();
	const steps = Math.max(1, Math.ceil(from.distanceTo(end) / (GIRTH / 2)));
	for (let k = 0; k <= steps; k++) {
		p.lerpVectors(from, end, k / steps);
		if (Math.hypot(p.x - feet.x, p.z - feet.z) < GIRTH && p.y > feet.y && p.y < feet.y + TALL) return p;
	}
	return null;
}

/** Has it hurt them, unless it is warded off for `cost`. Returns whether it was. */
export function wounds(game: Game, way: Vector3, harm: number, cost: number): boolean {
	const { jolt, life, pack } = game;
	const met = ward(game, way, cost);
	if (met) {
		if (met !== 'breaks') jolt.x = JOLT / 3;
		return true;
	}
	if (life.hurt(pack.soften(harm))) {
		jolt.x = JOLT;
		dents(game);
	}
	return false;
}
