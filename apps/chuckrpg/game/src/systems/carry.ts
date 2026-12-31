import { Matrix4, Quaternion, SkinnedMesh, Vector3, type Texture } from 'three';
import { facing, type Pose } from '../arms';
import { Struck, seen, targets, type Game, type System } from '../game';
import { touched } from '../limbs';
import type { Aim } from '../moves';
import { surface } from '../psx';
import type { Piece } from '../sever';
import { chip } from '../strike';
import { LED } from '../walker';
import { sorts } from '../sorts';
import { isWord, words } from '../words';

/** How far from the eye something on the floor can be to be taken, and how near the player then comes to it, in metres. */
const REACH = 2.4;
const STANDS = 0.5;
/** How long a hand takes to get down to it, how long it may take, and how long it takes to bring it up, in seconds. */
const DOWN = 0.3;
const GIVES_UP = 0.9;
const UP = 0.38;
/** How far the player stoops for it, in metres. */
const STOOP = 0.62;
/** How far from its cut end a limb is held, and how far the middle of a head is from the palm, in metres. */
const ALONG = 0.05;
/** When in a throw it is let go, and when the hand is back. */
const LETS_GO = 0.2;
const THROWN = 0.34;
/** How fast it is thrown, in metres a second, how slow it no longer hurts, and how many sword blows of push it has. */
const FAST = 8.5;
const SLOW = 2.5;
const FORCE = 1.1;

/** A limb stands up out of the fist; a head sits on the open palm. */
const CLUB: Pose = { at: [0.2, -0.19, -0.4], point: [-0.3, -0.3, -0.9], palm: [-0.93, 0.2, 0.2], curl: 0.7 };
const PLATE: Pose = { at: [0.22, -0.2, -0.4], point: [-0.2, 0.05, -0.97], palm: [-0.1, 0.98, 0.05], curl: 0.25 };
const BACK: Pose = { at: [0.22, -0.02, -0.24], point: [-0.2, 0.75, -0.6], palm: [-0.6, 0.2, -0.75], curl: 0.6 };
const OUT: Pose = { at: [0.06, -0.06, -0.5], point: [-0.1, -0.1, -1], palm: [-0.3, -0.95, 0], curl: 0.1 };

/** A hand is held by its wrist, or the fist would hide it. */
const along = ({ ends: [a, b] }: Piece) => Math.min(ALONG, a.distanceTo(b) * 0.2);

const ease = (t: number) => t * t * (3 - 2 * Math.min(1, t));
const blend = (a: Aim, b: Aim, t: number): Aim => ({ at: a.at.clone().lerp(b.at, t), turn: a.turn.clone().slerp(b.turn, t), curl: a.curl + (b.curl - a.curl) * t });

/** What a piece is called by whoever picks it up. */
export function called({ limb }: Piece): string {
	const key = `limbs.${limb.replace(/_[lr]$/, '')}`;
	return isWord(key) ? words(key) : limb;
}

/** What lies before the player to be taken. */
export function before(game: Game): Piece | null {
	const { camera } = game.stage;
	if (game.outside || game.hands.touch || game.hands.holding) return null;
	const piece = game.gore.ahead(camera.position, camera.getWorldDirection(new Vector3()), REACH);
	return piece && seen(game, piece.ends[0].clone().setY(piece.ends[0].y + 0.05)) ? piece : null;
}

/** Picks up what has come off bodies with the left hand, carries it, and throws it. `reach` goes before the player moves, `follow` after. */
export function carry(game: Game): { reach: System; follow: System } {
	const { feet, hands, legs, stage } = game;
	const { camera, near, world } = stage;
	const { left } = hands;
	const within = (map: Texture) => surface({ map, smooth: true, place: camera.matrixWorld });
	let take: { piece: Piece; step: 'down' | 'up' | 'throw'; t: number; out: number; from: Aim | null; was: { at: Vector3; turn: Quaternion } | null; materials: SkinnedMesh['material'][] } | null = null;
	let flying: { piece: Piece; last: Vector3; hit: Set<number> } | null = null;

	const { body } = game.figures;
	const { map } = body.material as unknown as { map: Texture };
	const skin = (blood: typeof game.mine, of = map) => surface({ map: of, smooth: true, cut: true, place: camera.matrixWorld, blood });
	// Drawn once at the start, or taking the first would stop the game to compile it.
	for (const material of [skin(game.mine), within(map)]) {
		const mesh = sorts(new SkinnedMesh(body.geometry, material));
		mesh.bind(body.skeleton, body.bindMatrix);
		mesh.frustumCulled = false;
		mesh.visible = false;
		world.add(mesh);
		game.later.push(mesh);
	}

	/** The hand over a piece on the floor, as far toward it as the arm goes. */
	function over(piece: Piece): Aim {
		const turn = camera.quaternion.clone().invert();
		const [a, b] = piece.ends;
		const at = camera.worldToLocal(a.clone().lerp(b, 0.2));
		const palm = new Vector3(0, -1, 0).applyQuaternion(turn);
		const point = at.clone().setY(at.y * 0.5).normalize();
		const { shoulder } = left;
		const way = at.sub(shoulder);
		return { at: way.clampLength(0, left.reach * 0.94).add(shoulder).addScaledVector(palm, -0.03), turn: facing(point, palm), curl: 0.2 };
	}

	/** Where the hand holds it, in the camera's own space. */
	function held(piece: Piece): { at: Vector3; turn: Quaternion } {
		left.grip.updateWorldMatrix(true, false);
		const at = left.grip.getWorldPosition(new Vector3());
		const own = left.grip.getWorldQuaternion(new Quaternion());
		const palm = new Vector3(1, 0, 0).applyQuaternion(own);
		if (piece.limb === 'head') {
			// Its face is turned to whoever carries it.
			const { bones, boneInverses } = piece.skin.skeleton;
			// A piece's bones have no names, but are in the body's order.
			const n = body.skeleton.bones.findIndex((b) => b.name === 'head');
			const face = new Vector3(0, 0, 1).transformDirection(new Matrix4().multiplyMatrices(bones[n].matrixWorld, boneInverses[n]));
			const turn = facing(new Vector3(0.25, 0, 1), new Vector3(0, 1, 0)).multiply(facing(face, piece.stem).invert());
			return { at: at.addScaledVector(palm, -0.02), turn };
		}
		const stem = new Vector3(0, 1, 0).applyQuaternion(own);
		// What bends, bends away from the player.
		const knuckles = new Vector3(0, 0, -1).applyQuaternion(own);
		return { at: at.addScaledVector(palm, piece.r - 0.02).addScaledVector(stem, -along(piece)), turn: facing(stem, knuckles).multiply(facing(piece.stem, piece.bend).invert()) };
	}

	const meshes = (piece: Piece) => piece.figure.children as SkinnedMesh[];

	/** Draws it with the hands, in their space. */
	function lift(piece: Piece): SkinnedMesh['material'][] {
		const was = meshes(piece).map((m) => m.material);
		const { map, uBlood, uBorn, uSinged } = (was[0] as ReturnType<typeof surface>).uniforms;
		const own = skin(game.mine, map.value);
		Object.assign(own.uniforms, { uBlood, uBorn, uSinged });
		[meshes(piece)[0].material, meshes(piece)[1].material] = [own, within((was[1] as ReturnType<typeof surface>).uniforms.map.value)];
		near.add(piece.figure);
		return was;
	}

	/** Puts it back in the room, thrown at `way`. */
	function drop(way: Vector3): void {
		const { piece, materials } = take!;
		const { figure } = piece;
		meshes(piece).forEach((m, i) => (m.material = materials[i]));
		world.add(figure);
		camera.localToWorld(figure.position);
		figure.quaternion.premultiply(camera.quaternion);
		// An arm held out can be through a wall.
		const wall = game.ground.struck(camera.position, figure.position);
		if (wall) figure.position.copy(wall.at).addScaledVector(wall.normal, piece.r * 1.5);
		piece.release([way.clone(), way.clone().multiplyScalar(1.35)]);
		game.carries = null;
		flying = { piece, last: piece.end.clone(), hit: new Set() };
	}

	const ahead = (fast: number) => camera.getWorldDirection(new Vector3()).multiplyScalar(fast);

	function fly(dt: number): void {
		if (!flying || !dt) return;
		const { piece, last, hit } = flying;
		if (piece.still || piece.carried || !piece.figure.parent) return void (flying = null);
		const way = piece.end.clone().sub(last);
		const speed = way.length() / dt;
		if (speed > SLOW)
			for (const e of targets(game)) {
				const on = hit.has(e) ? null : touched(last, piece.end, piece.r, Struck[e].limbs);
				if (!on) continue;
				hit.add(e);
				Struck[e].hit(way.clone().normalize(), FORCE * Math.min(1, speed / FAST), on.at);
				if (Struck[e].bleeds) game.spray.shed(on.at, way.clone().normalize(), 0.8, 2e-5);
				else chip(game, Struck[e], on.at, way.clone().normalize());
				piece.push(way.clone().multiplyScalar(-0.8 / dt));
			}
		last.copy(piece.end);
	}

	function stoop(much: number): void {
		game.sink = STOOP * ease(much);
		legs.stoops = much > 0.3;
	}

	const reach: System = (dt) => {
		const asked = game.takes;
		game.takes = false;
		fly(dt);
		if (asked && !take) {
			const piece = game.kick || game.led || !feet.grounded ? null : before(game);
			if (piece) take = { piece, step: 'down', t: 0, out: 0, from: null, was: null, materials: [] };
		} else if (asked && take?.step === 'up' && take.t >= UP) [take.step, take.t] = ['throw', 0];
		if (!take) return;
		take.t += dt;
		const { piece, step, t } = take;
		if (game.life.dead !== null || hands.holding || !piece.figure.parent) {
			if (game.carries) drop(ahead(0.6));
			stoop(0);
			return void (take = hands.touch = null);
		}

		if (step === 'down') {
			const way = piece.ends[0].clone().sub(camera.position).setY(0);
			const far = way.length() - STANDS;
			if (far > 0.02) game.led = way.normalize().multiplyScalar(Math.min(LED, far / Math.max(dt, 1e-3)));
			else game.pace = 0;
			take.out = Math.min(1, take.out + dt / DOWN);
			stoop(take.out);
			hands.touch = { aim: () => over(piece), out: take.out };
			if (take.out < 1 || (far > 0.1 && t < GIVES_UP)) return;
			Object.assign(take, { step: 'up', t: 0, from: over(piece), materials: lift(piece), was: { at: camera.worldToLocal(piece.figure.position.clone()), turn: camera.quaternion.clone().invert().multiply(piece.figure.quaternion) } });
			game.carries = piece;
			piece.carried = piece.end.clone();
			game.pace = 1;
			return;
		}

		const rest = left.aim(piece.limb === 'head' ? PLATE : { ...CLUB, curl: Math.min(0.95, Math.max(0.35, 1.05 - piece.r * 9)) });
		if (step === 'up') {
			const up = Math.min(1, t / UP);
			if (t - dt < UP) stoop(1 - up);
			hands.touch = { aim: () => (up < 1 ? blend(take!.from!, rest, ease(up)) : rest), out: 1 };
			return;
		}
		const [back, out] = [left.aim(BACK), left.aim(OUT)];
		const wind = LETS_GO * 0.55;
		const aim = t < wind ? blend(rest, back, ease(t / wind)) : blend(back, out, Math.min(1, (t - wind) / (LETS_GO - wind)));
		if (t >= LETS_GO && game.carries) drop(ahead(FAST).add(new Vector3(0, 1.4, 0)));
		const gone = Math.max(0, (t - LETS_GO) / (THROWN - LETS_GO));
		if (gone >= 1) return void (take = hands.touch = null);
		hands.touch = { aim: () => aim, out: 1 - gone };
	};

	const follow: System = () => {
		if (!take || !game.carries) return;
		const { piece, was, t, step } = take;
		const { figure } = piece;
		const to = held(piece);
		const k = step === 'up' ? ease(Math.min(1, t / (UP * 0.6))) : 1;
		figure.position.copy(was!.at).lerp(to.at, k);
		figure.quaternion.copy(was!.turn).slerp(to.turn, k);
		piece.carried!.copy(figure.position).applyMatrix4(camera.matrixWorld);
	};
	return { reach, follow };
}
