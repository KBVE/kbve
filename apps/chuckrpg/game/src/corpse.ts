import { Vector3 } from 'three';
import type { Foe } from './foe';
import { Body, Enemy, Side, Struck, bodies, seen, type Game } from './game';
import { Hound } from './hound';
import { lost } from './sever';
import type { Target } from './target';
import { RAISED, home } from './systems/foes';
import { SEAMS, Wolf } from './wolf';

/** The limbs that are torn off a body for their bones, those it can still be raised without first. */
const GIVES = ['upperarm_l', 'upperarm_r', 'thigh_l', 'thigh_r'] as const;
/** The same of a wolf, which does not get up again without any of them. */
const LEGS = ['fore_l', 'fore_r', 'hind_l', 'hind_r'] as const;
export type Gives = (typeof GIVES)[number] | (typeof LEGS)[number];
/** A body that has died, or was raised. */
export type Corpse = Foe | Wolf;
/** How near the middle of the view something has to be, as a cosine. */
const SEEN = 0.9;

/** The next limb a body has to give, if it has any left. */
export const gives = (gone: number, wolf = false): Gives | null => (wolf ? LEGS.find((limb) => !SEAMS.lost(gone, limb)) : GIVES.find((limb) => !lost(gone, limb))) ?? null;
/** Every limb it still has, its head too. */
export const limbsOf = (gone: number, wolf = false): string[] => (wolf ? ['head', ...LEGS, 'tail'].filter((limb) => !SEAMS.lost(gone, limb)) : ['head', ...GIVES].filter((limb) => !lost(gone, limb)));
/** Whether it is a wolf's, and what it has lost, as the two above ask for them. */
export const left = (of: Corpse): [gone: number, wolf: boolean] => [of.gone, of instanceof Wolf];

/** The dead the player fights, that lie where the player is. */
export const lying = (game: Game, fit: (foe: Foe) => boolean = () => true): number[] => bodies(game).filter((e) => Side[e] === 'foe' && Enemy[e].fallen && fit(Enemy[e]));

/** The same as themselves, and the wolves that lie there. */
export const corpses = (game: Game, fit: (of: Corpse) => boolean = () => true): Corpse[] => [...lying(game).map((e) => Enemy[e]), ...(game.outside ? (game.wolves?.dead() ?? []) : [])].filter(fit);

/** The player's own dead who are on their feet where the player is. */
export const upright = (game: Game): number[] => bodies(game).filter((e) => home(e)?.startsWith(RAISED) && !Enemy[e].fallen);

/** One of the player's own dead who is up, whatever it was. */
export interface Raised {
	of: Corpse;
	/** Mends that share of what it has when whole. */
	mends(share: number): void;
	falls(): void;
}
export const raised = (game: Game): Raised[] => [
	...upright(game).map((e) => ({ of: Enemy[e], mends: (share: number) => void Enemy[e].heal(share), falls: () => Enemy[e].die(new Vector3(Math.random() - 0.5, 0, Math.random() - 0.5).normalize()) })),
	...game.hounds.filter(({ hound }) => hound.up && !hound.fallen).map((h) => ({ of: h.hound, mends: (share: number) => h.hound.mends(share), falls: () => h.falls() })),
];

/** Which of `all` is most nearly looked at from `from` along `way`, within `far` metres. */
export function towards<T>(from: Vector3, way: Vector3, far: number, all: readonly T[], where: (of: T) => Vector3): T | null {
	const look = way.clone().normalize();
	let [best, most]: [T | null, number] = [null, SEEN];
	for (const one of all) {
		const to = where(one).sub(from);
		const long = to.length();
		const on = to.dot(look) / Math.max(1e-3, long);
		if (long < far && on > most) [best, most] = [one, on];
	}
	return best;
}

/** Whether the player sees a body, which lies on the floor that would hide its middle. */
export const inView = (game: Game, foe: Pick<Target, 'middle'>): boolean => seen(game, foe.middle.lerp(game.stage.camera.position, 0.12));

/** Tears a whole limb off someone, sent flying at `fly`, in metres a second. */
export function rend(game: Game, of: Corpse, limb: string, fly: Vector3): void {
	const body = of instanceof Hound ? of.husk.body : Body[Struck.indexOf(of)];
	if (body && !body.seams.lost(of.gone, limb)) game.gore.sever(of, body, body.seams.of(limb)[0], fly);
}
