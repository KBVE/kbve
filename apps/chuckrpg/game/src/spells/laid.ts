import { Vector3 } from 'three';
import type { Caster } from '../book';
import { Enemy, Side, Struck, bodies, targets, type Game } from '../game';
import { heals } from '../pack';

/** How far to the side of whom it is laid on the caster may look, in metres. */
const ASIDE = 0.6;
/** Nearer than this to where the caster stands it is they themselves, in metres. */
const SELF = 0.3;
const BREAST = 1.2;

/** Which of `all` is looked at from `from` along `way`, by number: the one nearest the middle of the view within `reach` metres, or -1. */
export function looked(from: { x: number; z: number }, way: { x: number; z: number }, all: readonly { x: number; z: number }[], reach: number): number {
	const long = Math.hypot(way.x, way.z) || 1;
	const [dx, dz] = [way.x / long, way.z / long];
	let [best, least] = [-1, ASIDE];
	all.forEach((at, i) => {
		const [x, z] = [at.x - from.x, at.z - from.z];
		const off = Math.abs(x * dz - z * dx);
		if (x * dx + z * dz <= 0 || Math.hypot(x, z) > reach || off >= least) return;
		[best, least] = [i, off];
	});
	return best;
}

/** On whom a spell is laid: the one who casts it, the player, one of the player's allies, or someone else's body. */
export interface Laid {
	who: 'caster' | 'me' | 'ally' | 'other';
	/** An ally's number. */
	e?: number;
	/** Where they stand, which follows them; null for the caster and the player. */
	at: Vector3 | null;
}

/** On whom one that reaches `reach` metres is laid as `by` looks, or as the player does when there is nobody else. Allies the player has no use of it for are left out by `suits`. */
export function laid(game: Game, reach: number, by?: Caster, suits: (e: number) => boolean = () => true): Laid {
	const own = !by || by.own;
	const { feet, fellows, life } = game;
	const foot = by?.foot ?? new Vector3(feet.x, feet.y, feet.z);
	const way = own ? game.stage.camera.getWorldDirection(new Vector3()) : by.way;
	const me = new Vector3(feet.x, feet.y, feet.z);
	const all: { who: Laid['who']; e?: number; at: Vector3 }[] = [
		...(own || life.dead !== null ? [] : [{ who: 'me' as const, at: me }]),
		...bodies(game).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen && (!own || suits(e))).map((e) => ({ who: 'ally' as const, e, at: Enemy[e].at })),
		...fellows.map((at) => ({ who: 'other' as const, at })),
	].filter(({ at }) => Math.abs(at.y - foot.y) < 1.5 && Math.hypot(at.x - foot.x, at.z - foot.z) > SELF && !game.ground.struck(foot.clone().setY(foot.y + BREAST), at.clone().setY(at.y + BREAST)));
	const on = all[looked(foot, way, all.map((a) => a.at), reach)];
	return on ? { ...on, at: on.who === 'me' ? null : on.at } : { who: 'caster', at: null };
}

/** Whether whoever it was laid on is still there to be seen. */
export const there = (game: Game, { who, e, at }: Laid): boolean => (who === 'other' ? game.fellows.includes(at!) : who === 'ally' ? !!Enemy[e!] && !Enemy[e!].fallen && Enemy[e!].at === at && bodies(game).includes(e!) : true);

/** How much of an ally's limbs so many points of health are, as the draught that gives them all back has it. */
export const share = (points: number): number => Math.min(1, points / heals('potion'));

/** The way from `eye` a blow on someone there comes from: one who strikes, or else the nearest. */
export function whence(game: Game, eye: Vector3): Vector3 {
	const far = (e: number) => Struck[e].middle.distanceTo(eye) - (Enemy[e]?.edge() ? 3 : 0);
	const [e] = targets(game).filter((e) => !Struck[e].fallen).sort((a, b) => far(a) - far(b));
	return e === undefined ? new Vector3(0, 0, -1) : Struck[e].middle.clone().sub(eye).normalize();
}
