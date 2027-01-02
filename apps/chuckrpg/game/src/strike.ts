import { POINTS, suffers } from './hurts';
import { Line3, Vector3, type Mesh } from 'three';
import type { Sear } from './burn';
import { part } from './figures';
import { Bleeds, Body, Enemy, Folk, Hide, Struck, targets, type Game } from './game';
import { FIRE, KINDLES, LIGHTS, spent } from './hilt';
import { touched, type Crossing, type Limb } from './limbs';
import { EDGE } from './sword';
import { softened } from './pack';
import { learnsDead } from './practice';
import { RISEN } from './risen';
import type { Target } from './target';
import { harder } from './traits';

/** How much of a full sword blow a bare hand is worth. It weakens a limb, but takes none off. */
const FIST = 0.35;
const STEEL = 1.5;
/** And a torch, which sets alight besides, for so long, in seconds. */
const CLUB = 0.5;
const ALIGHT = 1;
/** How much of that tells on what is bigger than a body: it is the player's to bring down. */
const SMALL = 0.3;

/** How long the splinters of each are, in metres, and how likely a full blow is to knock a whole bone out. */
const BREAKS = { skeleton: { size: 0.07, out: 0.6 }, 'bone-triceratops': { size: 0.26, out: 0.8 } };

/** What a blow at `at` breaks off one who is all bone: splinters, and often the rib or the small bone that it met. */
export function chip(game: Game, hit: Target, at: Vector3, way: Vector3, much = 1): void {
	if (hit.bleeds || (hit.kind !== 'skeleton' && hit.kind !== 'bone-triceratops')) return;
	const { bones, figures } = game;
	const of = Body[Struck.indexOf(hit)];
	const map = hit.kind === 'skeleton' ? figures.shapes.skeleton.skin : figures.beast.skin;
	const { size, out } = BREAKS[hit.kind];
	bones.splinter(of, at, way, Math.ceil(4 * much), size, map);
	if (Math.random() < out * much) bones.knock(of, hit.gone, at, way, map);
}

/** Where a hot blade that goes `across` a limb at `at` chars it, struck by someone at `eye`. */
export function seared(limb: Limb, at: Vector3, across: Vector3, eye: Vector3): Sear {
	const half = across.clone().multiplyScalar(limb.r * 0.9);
	return { a: at.clone().sub(half), b: at.clone().add(half), from: at.clone().sub(eye).normalize() };
}

/** Opens a limb at `at`, from one side of it to the other, cut `across` by someone at `eye`. */
export function wound(game: Game, hit: Target, limb: Limb, at: Vector3, across: Vector3, eye: Vector3, much = 1): void {
	const { stage } = game;
	const from = at.clone().sub(eye).normalize();
	const along = across.clone().multiplyScalar(limb.r * 1.2 * much);
	if (!hit.bleeds) return chip(game, hit, at, across, much);
	const deep = (1 + limb.hurt) * much;
	hit.blood.paint(stage.renderer, part(hit.figure, 'body'), { at: at.clone().addScaledVector(across, limb.r * 0.8 * much), from, along, size: Math.min(0.05, limb.r * 0.6) * deep, drip: 0.16 * deep, flecks: (0.1 + limb.r) * much, on: limb.bone });
}

/** How wide a wound in a hide is, in metres. */
const OPENS = 0.03;

/** A blow on what is struck through its Hide, seen `from` there: it takes `harm` and opens `along`, running `runs` down. Gives whether it bled. */
export function gash(game: Game, e: number, at: Vector3, from: Vector3, harm: number, along: Vector3, runs: number): boolean {
	if (!Hide[e].dead()) suffers(Hide[e], harm * POINTS, at);
	Hide[e].hurt(harm, from.clone().setY(0).normalize());
	const bleeds = Bleeds[e];
	if (!bleeds) return false;
	bleeds.coat.paint(game.stage.renderer, bleeds.skin, { at, from, along, size: OPENS, drip: runs, flecks: 0.16 });
	return true;
}

/** The limb of anyone's that a ball of radius `r` meets soonest. */
export function meets(game: Game, from: Vector3, to: Vector3, r: number, all = targets(game)): { e: number; on: Crossing } | null {
	let best: { e: number; on: Crossing } | null = null;
	const [way, at] = [new Line3(from, to), new Vector3()];
	for (const e of all) {
		const { limbs, middle, size } = Struck[e];
		if (way.closestPointToPoint(middle, true, at).distanceTo(middle) > size + r) continue;
		const on = touched(from, to, r, limbs);
		if (on && (!best || on.at.distanceTo(from) < best.on.at.distanceTo(from))) best = { e, on };
	}
	return best;
}

/** What an arrow takes of a limb, loosed softly and drawn all the way, and how much more of a head. */
const ARROWS = [0.5, 2.2];
const HEAD = 1.5;
/** What one takes from a hide, and how far the wound there runs down, in metres. */
const HIDE = [0.8, 2.6];
const RUNS = [0.25, 0.5];

const between = ([soft, full]: number[], pull: number) => soft + (full - soft) * pull;
/** How many times as hard an arrow of `by` goes in: only the player's, who is null, by their agility. */
const deft = (game: Game, by: number | null) => (by === null ? harder(game.skills, 'agility') : 1);

/** An arrow going `way` into what is struck through its Hide. */
export function lodge(game: Game, e: number, at: Vector3, way: Vector3, pull: number, by: number | null): void {
	if (gash(game, e, at, way, between(HIDE, pull) * deft(game, by), new Vector3(0, 0.015, 0), between(RUNS, pull))) game.spray.shed(at, way.clone().negate(), 0.9, 2e-5);
}

/** An arrow going `way` into someone's limb. It goes through flesh without taking any of it off, but bones come apart. */
export function pierce(game: Game, e: number, limb: Limb, at: Vector3, way: Vector3, pull: number, by: number | null = null): void {
	const { gore, spray, stage } = game;
	const hit = Struck[e];
	const { seams } = Body[e];
	hit.hit(way, 0.35 + 0.5 * pull, at, by);
	const harm = softened(between(ARROWS, pull) * (limb.name === 'head' ? HEAD : 1) * deft(game, by), hit.armour ?? 0);
	if (hit.bleeds) {
		hit.blood.paint(stage.renderer, part(hit.figure, 'body'), { at, from: way, along: new Vector3(0, 0.015, 0), size: 0.022, drip: 0.2 + 0.2 * pull, flecks: 0.12, on: limb.bone });
		spray.shed(at, way.clone().negate(), 0.9, 2e-5);
		if (limb.health <= 0) return;
		hit.cut(limb, harm, way, true, true);
		return;
	}
	chip(game, hit, at, way, 0.3 + 0.5 * pull);
	if (hit.cut(limb, harm, way, true) === 'off' && !seams.lost(hit.gone, limb.name)) gore.sever(hit, Body[e], seams.at(limb.name, limb.along(at), hit.gone), way.clone().multiplyScalar(1.5 + pull).setY(1.4));
}

/** One body's blow landing on another's `limb`, by number, at `at` and going `across` it. */
export function strike(game: Game, by: number, on: number, limb: Limb, at: Vector3, across: Vector3): void {
	const [from, to] = [Enemy[by], Struck[on]];
	const { gore, spray, stage } = game;
	const { seams } = Body[on];
	const bare = !from.item?.blood;
	const way = to.at.clone().sub(from.at).setY(0).normalize();
	to.hit(way.clone().add(across).normalize(), bare ? 0.5 : 0.8, at, by);
	wound(game, to, limb, at, across, at.clone().addScaledVector(way, -1), bare ? 0.5 : 1);
	if (from.torch) game.burning.kindle(to, limb, ALIGHT, { a: at, b: at, from: way });
	const hot = bare ? 0 : from.heat.blade;
	if (hot) from.heat.blade = spent(hot);
	if (hot > LIGHTS) game.burning.kindle(to, limb, KINDLES * hot, seared(limb, at, across, at.clone().addScaledVector(way, -1)));
	if (from.item?.blood && to.bleeds) {
		from.item.blood.paint(stage.renderer, from.item.mesh as Mesh, { at: new Vector3(0, EDGE[0] + (EDGE[1] - EDGE[0]) * 0.7, 0).applyMatrix4(from.item.mesh.matrixWorld), along: new Vector3(0, 0, 0), size: 0.03, drip: 0.1, flecks: 0.2 });
		spray.start(at, way);
	} else if (to.bleeds) spray.shed(at, way, 0.8, 2e-5);
	const harm = (from.torch ? CLUB : bare ? FIST : STEEL * from.cuts + FIRE * hot) * (to.post ? 1 : SMALL);
	if (RISEN.has(from)) learnsDead(game, harm);
	if (to.cut(limb, harm, across) !== 'off' || seams.lost(to.gone, limb.name) || Folk[on]) return;
	gore.sever(to, Body[on], seams.at(limb.name, limb.along(at), to.gone), across.clone().multiplyScalar(1.8).addScaledVector(way, 0.8).setY(1.4 + Math.random() * 0.6));
}
