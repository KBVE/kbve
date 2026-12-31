import { Line3, Mesh, Quaternion, Vector3 } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { facing, type Pose, type Triple } from '../arms';
import type { Arrow, Meets } from '../arrows';
import { Archer, Bow, LONG, TAKES, arrow, nock } from '../bow';
import { Body, Enemy, Hide, Side, Struck, here, In, targets, those, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { harm } from '../harm';
import { blend, type Aim } from '../moves';
import { ARROW, SWORD } from '../pack';
import { surface } from '../psx';
import { lodge, meets, pierce } from '../strike';
import { PROPS } from '../props';
import { USES } from '../wear';
import { batter } from '../wreck';
import { hidden } from './crowd';
import { exposed } from './folk';
import { comes, wounds } from './shot';
import { wears } from './wear';
import { GONE } from '../tips';
import { words } from '../words';

/** How the bow is carried, and how it is held out to shoot. */
const REST: Pose = { at: [0.31, -0.33, -0.46], point: [-0.35, 0.05, -0.93], palm: [-0.85, -0.42, 0.3], curl: 0.95 };
const AIMS: Pose = { at: [0.06, -0.13, -0.5], point: [0, 0.05, -1], palm: [-0.97, 0.24, 0], curl: 0.95 };
/** The other hand: at the quiver behind the shoulder, over it with an arrow, and behind the string. */
const BACK: Pose = { at: [0.2, 0.04, -0.04], point: [-0.1, 0.75, 0.65], palm: [-0.95, 0, -0.2], curl: 0.5 };
const OVER: Pose = { at: [0.2, 0.06, -0.36], point: [-0.2, 0.85, -0.45], palm: [-0.95, -0.2, 0.1], curl: 0.62 };
const HOOK: Pose = { at: [0, 0, 0], point: [-0.25, 0.12, -0.95], palm: [-0.92, -0.2, 0.25], curl: 0.62 };
/** Where the wrist is from the string it hooks, in metres. */
const WRIST: Triple = [0.028, -0.022, 0.098];
/** How far to the side of the stave an arrow lies, how high over the middle of the grip, and how far it leans, in metres and radians. */
const SHELF = { out: 0.017, up: 0.045 };
const CANT = 0.3;
/** How fast it comes up, a second, and how far down it is while the hand is at something else, in metres. */
const COMES = 6;
const RISE = 0.6;
/** How far off something can be to be aimed at, in metres. */
const SEEN = 40;

/** How many arrows in one break on stone, on bone, on a shield or a blade, on wood and in flesh. */
const BREAKS = { stone: 0.3, bone: 0.25, guard: 0.3, wood: 0.15, flesh: 0.12 };
/** Which way one points as it comes out of the quiver. */
const OUT = new Vector3(0.1, -0.75, 0.65).normalize();

const UP = new Vector3(0, 1, 0);
const DOWN = new Vector3(0.15, -0.9, -0.35).normalize();

const ease = (t: number) => t * t * (3 - 2 * t);

type Where = (typeof In)[number];
const PLACES: readonly Where[] = ['dungeon', 'valley'];

/** Draws the bow, and looses arrows that stick in whatever they hit. */
export function archery(game: Game): System {
	const { aims, arrows, feet, hands, life, me, pack, stage, warren } = game;
	const { camera, near } = stage;
	const look = arrows.mesh.material as ReturnType<typeof surface>;
	const wood = surface({ map: look.uniforms.map.value, smooth: true, shine: 0.25, place: camera.matrixWorld });
	const bow = new Bow(wood);
	const shaft = new Mesh(mergeGeometries(arrow())!, wood);
	shaft.frustumCulled = false;
	bow.mesh.visible = shaft.visible = false;
	near.add(bow.mesh, shaft);
	stage.world.add(arrows.mesh);
	game.later.push(arrows.mesh);

	const { archer } = aims;
	/** How far it is in hand, how far it is held out, and how far the string still shakes, 0 to 1 each. */
	let [out, up, hums] = [0, 0, 0];
	const mine = { aim: draws, out: 0 };
	const [grip, stem, ahead, to, tied] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const own = new Quaternion();

	/** The end of the view's middle: what is there, or else far off. */
	function aimed(): Vector3 {
		const { position } = camera;
		const far = camera.getWorldDirection(new Vector3()).multiplyScalar(SEEN).add(position);
		const first = (place: Where, from: Vector3, to: Vector3) => {
			const wall = game.lies[place].ground.struck(from, to)?.at ?? to;
			return (meets(game, from, wall, 0.02, targets(game, place))?.on.at ?? wall).clone();
		};
		const own = here(game);
		const door = game.realm.in ? null : game.doorway(own, position, far);
		const near = first(own, position, door?.at ?? far);
		if (!door || near.distanceToSquared(door.at) > 1e-6) return near;
		return door.back(first(door.to, door.there(door.at), door.there(far)));
	}

	/** What an arrow does to what it meets. Those loosed by foes go past their own kind. */
	function met(place: Where, a: Arrow, from: Vector3, end: Vector3): ReturnType<Meets> {
		const { arrows, ground } = game.lies[place];
		const wall = ground.struck(from, end);
		const stop = wall?.at ?? end;
		const way = a.way.clone().normalize();
		const on = meets(game, from, stop, 0.015, a.by === null ? targets(game, place) : [...those(game, place).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen), ...(place === 'valley' && Side[a.by] === 'foe' ? exposed(game) : [])]);
		const player = a.by !== null && place === here(game) && life.dead === null && game.awake ? comes(game, from, on?.on.at ?? stop) : null;
		if (player) {
			return { at: player, held: null, breaks: wounds(game, way, harm(Enemy[a.by!]), COSTS.arrow) ? BREAKS.guard : BREAKS.flesh };
		}
		const path = new Line3(from, on?.on.at ?? stop);
		const middle = new Vector3();
		for (const p of place === 'valley' ? [] : warren.props(from, 2)) {
			if (!p.on || p.y === undefined) continue;
			const { h, w } = PROPS[p.kind];
			middle.set(p.x, p.y + h / 2, p.z);
			// What is small enough to go through does not stop it.
			const at = path.closestPointToPoint(middle, true, new Vector3());
			if (at.distanceTo(middle) < (h + w) / 4) batter(game, p, at, way);
		}
		const hide = hidden(game, from, on?.on.at ?? stop);
		if (hide) {
			const { e, at, bone } = hide;
			const hurt = Hide[e];
			lodge(game, e, at, way, a.pull, a.by);
			return { at, breaks: BREAKS.flesh, held: { bone, holds: () => Hide[e] === hurt, frees: () => hurt.dead() } };
		}
		if (on) {
			const hit = Struck[on.e];
			const { limb } = on.on;
			if (a.by === null && !hit.fallen) game.rage.lands();
			if (a.tipped) game.taints?.(on.e, a.tipped, limb, on.on.at, way);
			pierce(game, on.e, limb, on.on.at, way, a.pull, a.by);
			return { at: on.on.at, breaks: hit.bleeds ? BREAKS.flesh : BREAKS.bone, held: { bone: limb.bone, holds: () => Struck[on.e] === hit && !Body[on.e].seams.lost(hit.gone, limb.name), frees: () => !!hit.fallen } };
		}
		if (!wall) return null;
		const p = wall.of;
		if (p?.gate) return { at: wall.at, breaks: BREAKS.wood, held: { holds: () => !warren.swung(p) } };
		if (wall.iron) return { at: wall.at, held: null, breaks: BREAKS.stone };
		if (!p || !PROPS[p.kind].blows) return { at: wall.at, breaks: BREAKS.stone, held: { holds: () => true } };
		batter(game, p, wall.at, way);
		if (!warren.standing(p)) {
			arrows.stir();
			return { at: wall.at, held: null, breaks: BREAKS.wood };
		}
		const hung = warren.swung(p);
		return { at: wall.at, breaks: BREAKS.wood, held: { holds: () => warren.standing(p) && warren.swung(p) === hung } };
	}

	/** The arm as the bow is held out, with its stave leaning. */
	function holds(): Aim {
		const aim = hands.left.aim(AIMS);
		aim.turn.premultiply(new Quaternion().setFromAxisAngle(new Vector3(0, 0, 1), -CANT));
		return aim;
	}

	/** The hand that draws: to the quiver, over the shoulder to the string, and back with it. */
	function draws(): Aim {
		const { right } = hands;
		const hook = right.aim(HOOK);
		hook.at.copy(tied).add(new Vector3(...WRIST));
		if (archer.phase === 'loose') {
			hook.curl = 0.15;
			hook.at.z += 0.05 * (1 - archer.done);
			return hook;
		}
		if (archer.phase !== 'nock') return hook;
		const [back, over] = [right.aim(BACK), right.aim(OVER)];
		const t = brought();
		return t < 0.5 ? blend(back, over, ease(t * 2)) : blend(over, hook, ease(t * 2 - 1));
	}
	/** How far on its way from the quiver to the string an arrow is, 0 to 1. */
	const brought = () => (archer.phase === 'nock' ? Math.max(0, (archer.done - TAKES) / (1 - TAKES)) : 1);

	function shoot(pull: number): void {
		if (!pack.count(ARROW)) return;
		const [of] = game.lying.lets([{ ref: ARROW, count: 1 }], () => pack.take(ARROW));
		const from = new Vector3(0, LONG, 0).applyMatrix4(shaft.matrixWorld).applyMatrix4(camera.matrixWorld);
		const wall = game.ground.struck(camera.position, from);
		// With a wall at arm's length it would start beyond it.
		if (wall) from.copy(camera.position).lerp(wall.at, 0.5);
		const { tipped } = game;
		const shot = game.arrows.loose(from, aimed(), pull, null, tipped.arrows > 0 ? tipped.of : null);
		if (of) shot.of = of;
		else shot.pile = game.lying.pile;
		if (tipped.arrows > 0 && !--tipped.arrows) pack.news.push(words(GONE[tipped.of]));
		tipped.arrows = Math.min(tipped.arrows, pack.count(ARROW));
		wears(game, SWORD, USES.shot);
		hums = 1;
	}

	return (dt) => {
		const busy = life.dead !== null || game.menu !== null || hands.holding || hands.move !== null || game.shield.busy || game.carries !== null || (hands.touch !== null && hands.touch !== aims.reach) || game.realm.in;
		const ready = pack.bow && !busy;
		/** Whether the hand that draws is at something else. */
		const other = hands.works !== null && hands.works !== mine;
		const { fresh } = aims;
		aims.fresh = false;
		if (!ready || other || aims.lets) archer.stop();
		if (aims.lets) aims.held = aims.lets = false;
		const has = pack.count(ARROW) > 0;
		if (ready && fresh && !has) pack.news.push(words('news.no_arrows'));
		const burdened = pack.torch && !pack.shield;
		// It takes both hands.
		if (ready && !other && burdened && has && (fresh || aims.held)) game.torch.drops = true;
		const shot = ready && !other && !burdened && out === 1 ? archer.update(dt, has && aims.held, has && fresh) : null;
		// Pressed as it came up.
		if (fresh && ready && (out < 1 || (burdened && has))) aims.fresh = true;

		const active = archer.phase !== 'rest';
		const bears = pack.shield !== null && !active && !aims.held && !aims.fresh;
		out = Math.min(1, Math.max(0, out + (ready && !bears ? dt : -dt) * COMES));
		// At the shoulder it is in the hand, or gone at once onto the back.
		if (game.slung === 'held') out = 1;
		else if (game.slung === 'gone') [out, game.slung] = [0, null];
		up = Math.min(1, Math.max(0, up + (active ? dt : -dt) * 4.5));
		hums = Math.max(0, hums - dt * 5);

		// Its hand is free for anything else while nothing is being shot.
		if (up > 0 && !busy) hands.touch = aims.reach = { aim: holds, out: up };
		else {
			if (hands.touch === aims.reach) hands.touch = null;
			aims.reach = null;
			if (out > 0 && !hands.holds) hands.holds = { pose: REST, out };
		}
		const come = archer.phase === 'nock' ? Math.min(1, archer.done / (TAKES * 0.8)) : archer.phase === 'loose' ? 1 - Math.max(0, archer.done * 2 - 1) : 1;
		mine.out = come;
		if (active && !busy && !other) hands.works = mine;
		else if (hands.works === mine) hands.works = null;

		bow.mesh.visible = out > 0;
		shaft.visible = out > 0 && archer.nocked;
		if (!bow.mesh.visible) return finish();
		const { pull } = archer;
		bow.bend(pull + Math.sin(hums * 40) * hums * 0.06);
		const { grip: fist } = hands.left;
		fist.updateWorldMatrix(true, false);
		fist.getWorldPosition(grip);
		fist.getWorldQuaternion(own);
		stem.set(0, 1, 0).applyQuaternion(own);
		ahead.set(0, 0, -1).applyQuaternion(own);
		// An arrow on the string points at the middle of the view however the hand shakes.
		to.set(0, 0, -SEEN).sub(grip).normalize();
		ahead.lerp(to, ease(up)).normalize();
		bow.mesh.quaternion.copy(facing(ahead, stem));
		bow.mesh.position.copy(grip).setY(grip.y - RISE * (1 - out) ** 2);
		bow.mesh.updateMatrixWorld();
		tied.set(SHELF.out * 0.3, SHELF.up * 0.6, nock(pull)).applyMatrix4(bow.mesh.matrixWorld);
		if (shaft.visible) {
			to.set(SHELF.out, SHELF.up, 0).applyMatrix4(bow.mesh.matrixWorld).sub(tied).normalize();
			shaft.position.copy(tied);
			const t = brought();
			if (t < 1) {
				const hand = draws();
				const hook = hands.right.aim(HOOK);
				shaft.position.set(...WRIST).negate().applyQuaternion(hook.turn.invert()).applyQuaternion(hand.turn).add(hand.at);
				// Its point swings up from below.
				const swung = new Quaternion().slerp(new Quaternion().setFromUnitVectors(OUT, DOWN), Math.min(1, t * 2));
				if (t > 0.5) swung.setFromUnitVectors(OUT, DOWN).premultiply(new Quaternion().slerp(new Quaternion().setFromUnitVectors(DOWN, to), ease(t * 2 - 1)));
				to.copy(OUT).applyQuaternion(swung);
			}
			shaft.quaternion.setFromUnitVectors(UP, to);
		}
		shaft.updateMatrixWorld();
		if (shot !== null) shoot(shot);
		finish();

		function finish(): void {
			if (game.realm.in) return;
			// What is loosed through a doorway flies on there.
			for (const place of PLACES)
				game.lies[place].arrows.update(dt, (a, from, to) => met(place, a, from, to), place === here(game) && life.dead === null ? feet : null, (from, to) => {
					const door = game.doorway(place, from, to);
					return door && { at: door.at, out: door.there(door.at), turns: door.turns, to: game.lies[door.to].arrows };
				});
		}
	};
}
