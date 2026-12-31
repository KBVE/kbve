import type { Vector3 } from 'three';

/** What a plain sword blow takes, in points of health, as the zone and the spells count them. */
export const POINTS = 4;
/** How many are kept while nobody asks for them. */
const KEPT = 64;

/** What someone has just lost, in points of health, where on them, and whether it brings them nearer to falling. */
export interface Hurt {
	of: object;
	much: number;
	at: Vector3;
	vital: boolean;
}
const all: Hurt[] = [];

/** Tells of a hurt, whoever dealt it. */
export function suffers(of: object, much: number, at: Vector3, vital = true): void {
	if (much <= 0) return;
	if (all.length === KEPT) all.shift();
	all.push({ of, much, at: at.clone(), vital });
}
/** All since this was last asked. */
export const suffered = (): Hurt[] => all.splice(0);
