import { Vector3, type Mesh, type Object3D } from 'three';
import { addComponent } from 'bitecs';
import { belongings } from '../belongings';
import { TOKEN } from '../bounty';
import { gloss, words } from '../words';
import { quiver } from '../bow';
import type { Foe } from '../foe';
import { Body, Carries, Enemy, Struck, foes, seen, targets, type Game } from '../game';
import { notes } from '../leavings';
import { npcdb } from '../rows';
import { toggle } from '../menu';
import { ARROW, BOW, SWORD, slot, type Pack, type Ref } from '../pack';
import { raids } from '../raid';
import { calledBy } from '../ally';
import { part } from '../figures';
import { foe as laid } from '../sources';
import { life } from '../wear';
import { THRALL, allied, clothe, falls, home } from './foes';
import { rite } from './necromancy';
import { Wolf } from '../wolf';

/** How far from the eye it can be to be searched, in metres, and how near the middle of the view, as a cosine. */
const REACH = 2.5;
const SEEN = 0.94;
/** How worn a dead archer's bow may be, 0 to 1. */
const USED = 0.6;
/** How much of that one's is, 0 to 1: the same for all who look. */
const share = (id: string) => (Math.abs(Math.sin([...id].reduce((n, c) => n * 31 + c.charCodeAt(0), 7) % 9973)) * 43758.5453) % 1;

export interface Spoils {
	e: number;
	/** Who it was, or null for a beast that is skinned rather than searched. */
	foe: Foe | null;
	/** Where the hand goes. */
	at: Vector3;
	meshes: Object3D[];
}

/** The dead foe the player looks at and could search: not one they could give a face to instead. */
export function spoils(game: Game): Spoils | null {
	const { camera } = game.stage;
	if (game.carries || game.hands.move || game.aims.archer.phase !== 'rest' || rite(game)?.gives) return null;
	const look = camera.getWorldDirection(new Vector3());
	let [best, most]: [Spoils | null, number] = [null, SEEN];
	for (const e of [...foes(game), ...allied(game).filter((e) => falls(e) && Carries[e]?.grid.placed.length)]) {
		const foe = Enemy[e];
		if (!foe.fallen) continue;
		const { quiver, bow } = foe.spoils;
		const meshes = [quiver, bow].filter((m): m is Mesh => m !== null);
		// Whoever lies on their quiver hides it, so any of them will do.
		for (const at of [...meshes.map((m) => m.getWorldPosition(new Vector3())), foe.middle]) {
			const to = at.clone().sub(camera.position);
			const on = to.dot(look) / to.length();
			if (to.length() < REACH && on > most && seen(game, at.clone().lerp(camera.position, 0.12))) [best, most] = [{ e, foe, at, meshes: [part(foe.figure, 'body'), ...meshes] }, on];
		}
	}
	for (const e of targets(game)) {
		const wolf = Struck[e];
		if (!(wolf instanceof Wolf) || !wolf.fallen) continue;
		const at = wolf.middle;
		const to = at.clone().sub(camera.position);
		const on = to.dot(look) / to.length();
		if (to.length() < REACH && on > most && seen(game, at.clone().lerp(camera.position, 0.12))) [best, most] = [{ e, foe: null, at, meshes: [part(wolf.figure, 'body')] }, on];
	}
	return best;
}

let empty: Mesh['geometry'] | null = null;

/** Leaves on a raider no more than the one of the same name had left that was searched without a line. */
export function robs(game: Pick<Game, 'host' | 'robbed'>, id: string, theirs: Pack): void {
	const left = game.robbed.get(id);
	if (left) for (const ref of new Set(theirs.grid.placed.map(({ item }) => item.item_ref as Ref))) while (theirs.count(ref) > left.count(ref) && theirs.take(ref));
	if (!game.host) game.robbed.set(id, theirs);
}

/** What a dead one has on them, found the first time anyone looks. */
export function carried(game: Game, e: number): Game['pack'] {
	if (Carries[e]) return Carries[e];
	const foe = Enemy[e];
	const { arrows, bow } = foe.spoils;
	addComponent(game.ecs, e, Carries);
	const theirs = (Carries[e] = belongings(foe.kind, home(e), { arrows, bow: !!bow, worn: Math.round(life(BOW) * USED * share(home(e))) }));
	theirs.lacks = ([[BOW, bow ? 1 : 0], [ARROW, arrows]] as const).map(([ref, had]) => ({ ref, count: had - theirs.count(ref) })).filter(({ count }) => count > 0);
	notes(theirs);
	if (raids(home(e))) robs(game, home(e), theirs);
	game.host?.strips(home(e), theirs, e);
	return theirs;
}

/** Has one wear and hold only what it still has: the archer's bow and arrows, with what of them had no room in the bag, and its clothes. */
export function bare(game: Game, e: number): void {
	const [foe, theirs] = [Enemy[e], Carries[e]];
	const has = (ref: Ref) => theirs.count(ref) + theirs.lacks.reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0);
	const arrows = has(ARROW);
	if (arrows !== foe.spoils.arrows) foe.plunder(arrows, (empty ??= quiver(false)));
	if (foe.spoils.bow && !has(BOW)) foe.disarm();
	if (Body[e]) clothe(game, Body[e], foe, theirs);
}

/** Has a dead one with a price on them give what proves it. */
export function proves(game: Game, e: number): void {
	const hunt = game.hunts.of(game.warren.seed, home(e));
	if (hunt?.state === 'dead' && !game.pack.add(TOKEN)) {
		hunt.state = 'proven';
		game.pack.news.push(words('bounty.ring', { name: hunt.name }));
	}
}

/** Opens what they had on them beside the pack. What is taken from them shows on them. */
export function search(game: Game, { e, foe }: Spoils): void {
	if (!foe) return void (game.flays = e);
	if (falls(e)) {
		const [theirs, id] = [Carries[e], home(e)];
		const after = () => {
			if (Enemy[e] !== foe) return;
			if (Body[e]) clothe(game, Body[e], foe, theirs);
			if (foe.sword && !theirs.grid.placed.some(({ item }) => slot(item.item_ref) === SWORD)) foe.sword.mesh.visible = false;
		};
		return toggle(game, { pack: theirs, name: id === THRALL ? words('names.thrall') : calledBy(id), e, dead: true, after });
	}
	proves(game, e);
	const theirs = carried(game, e);
	game.host?.opens(e, theirs);
	const after = () => {
		notes(theirs);
		game.host?.took();
		// What shows on one who is getting up is still to fall.
		if (Enemy[e] === foe && !game.claims.includes(e)) bare(game, e);
	};
	toggle(game, { pack: theirs, name: gloss(npcdb[foe.kind].name), e, dead: true, after, from: laid(game.warren.seed, home(e)) });
}
