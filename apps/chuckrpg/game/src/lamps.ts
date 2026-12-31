import type { Vector4 } from 'three';
import { fires } from './valley';

/** How far from a place the fires about it burn in full, past where any house is drawn by as far as a fire stands from the middle of one it lights, and over how much more they go out, in metres. */
export const BURNS = 475;
const DIES = 30;

/** Puts the fires that stand near a place in `into`, the nearest of them if it has no room for all, and returns how many. Each reaches `reach` metres, and less the nearer it is to being left out. */
export function about(at: { x: number; z: number }, into: readonly Vector4[], reach: number, all: readonly { x: number; y: number; z: number }[] = fires()): number {
	const some = all.map((f) => ({ f, far: Math.hypot(f.x - at.x, f.z - at.z) })).filter(({ far }) => far < BURNS + DIES);
	if (some.length > into.length) some.sort((a, b) => a.far - b.far).length = into.length;
	some.forEach(({ f, far }, i) => into[i].set(f.x, f.y, f.z, reach * Math.min(1, (BURNS + DIES - far) / DIES)));
	return some.length;
}
