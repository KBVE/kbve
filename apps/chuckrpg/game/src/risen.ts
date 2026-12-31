import type { ShaderMaterial } from 'three';
import { part, type Kind } from './figures';
import type { Foe } from './foe';
import type { Hound } from './hound';
import { Enemy, Side, bodies, type Game } from './game';
import { professiondb } from './rows';
import { short } from './sever';

/** Every raised body that is seen, whoever holds it, with which of the strangers' faces or of the wolves' coats it has, if it has one. */
export const RISEN = new Map<Foe | Hound, number | null>();

/** What nobody is hauled up without. */
const NEEDS = ['head', 'thigh_l', 'thigh_r', 'shin_l', 'shin_r', 'foot_l', 'foot_r'];
export const stands = (gone: number): boolean => !NEEDS.some((limb) => short(gone, limb));

/** How many of the dead can be held at once: one, and one more for each thing the profession unlocks. */
export const holds = (game: Pick<Game, 'skills'>): number => ((now) => 1 + professiondb.necromancy.unlocks.filter((u) => u.level <= now).length)(game.skills.level('necromancy'));

/** What is said to others of a raised one: whose body it is, and which of the strangers' faces it has. */
export const told = (kind: Kind | 'wolf', face: number | null): string => `risen-${kind}${face === null ? '' : `-${face}`}`;
/** The same as it is heard, or null of one who lives. */
export function heard(said: string): { kind: string; face: number | null } | null {
	const [all, kind, face] = /^risen-([a-z]+)(?:-(\d+))?$/.exec(said) ?? [];
	return all ? { kind, face: face === undefined ? null : Number(face) } : null;
}

/** How near where a raised one is first seen the body it was lies, in metres. */
export const LAY = 1.6;
/** The body someone who was raised there got up from, if it is still seen lying. */
export function bodyAt(game: Game, { x, z }: { x: number; z: number }): number | null {
	const far = (e: number) => ((at) => Math.hypot(at.x - x, at.z - z))(Enemy[e].middle);
	return bodies(game).filter((e) => Side[e] === 'foe' && Enemy[e].fallen && far(e) < LAY).sort((a, b) => far(a) - far(b))[0] ?? null;
}

/** The colour of what has no blood left in it. */
export const PALE = [0.62, 0.78, 0.72] as const;
/** Has one look as the dead do. */
export function pall(foe: Foe | Hound, face: number | null): void {
	RISEN.set(foe, face);
	(part(foe.figure, 'body').material as ShaderMaterial).uniforms.uTint.value.setRGB(...PALE);
}
