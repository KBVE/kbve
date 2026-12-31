import { addComponent, addEntity, query, removeEntity } from 'bitecs';
import { AnimationUtils, Box3, Matrix4, Vector3, type AnimationClip, type Object3D, type Scene, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { heavens } from '../day';
import { Bulk, Hide, bulks, edge, type Game, type System } from '../game';
import { core } from './crowd';
import { Bee, named, type Played } from '../bee';
import { REACH, type Blade } from '../foe';
import { file } from '../files';
import { STANDS, fly, hatch, swat, swept, wander, type Flight } from '../insect';
import { surface } from '../psx';
import { nearest, type Bed } from '../flowers';
import { alone } from '../resting';
import { View, toured } from '../view';
import { sorted } from '../sorts';
import { HAMLET, footing, indoors } from '../valley';

/** What flies about the valley, one to each entity that has it. */
export const Insect: Flight[] = [];

/** How many there are about the player, and how near and far from them they come and go, in metres. */
const COUNT = 14;
const COMES = [1.5, 6] as const;
const GOES = 18;
/** How far off they are drawn and moved: they are there for whoever is near, and beyond this are not seen anyway. */
const SEEN = 16;
/** How far out of view one is still drawn, in metres, for a camera that turns fast; and the most of what one did unseen that is played as it is seen again, in seconds. */
const STRAYS = 1.5;
const LAPSE = 0.1;
/** How long a bee is, in metres, off where it would not be seen at its own size; and as near the eye as the hilt, where it is a bumblebee's. */
const LONG = 0.09;
const PERCHED = 0.025;
/** Between these, in metres from the eye, it goes from the one to the other. */
const OWN = [0.6, 3] as const;
/** How near the player is for it to turn its head to them, in metres. */
const WATCHES = 2.5;
/** How near, in metres, its feet are set on the ground. */
const PLANTS = 3;
/** How far off, in metres, its wings and legs move only so often, in seconds; a beat of its wings takes 0.13. */
const SELDOM = [[10, 0.045], [6, 0.03]] as const;
/** How near a blade has to pass a bee to swat it, in metres, and how long one swatted lies there. */
const SWATS = 0.09;
const LIES = 12;
/** How long the player stands still, sword out and hands idle, before a bee may come to the hilt, and how long one sits there, in seconds. */
const IDLE = [20, 70] as const;
const PERCHES = [8, 20] as const;
/** How far off a bee may be to come to the hilt, and how near it is when it sets down, in metres. */
const CALLS = 8;
const ALIGHTS = 0.07;
/** Where it sits on the sword, in the sword's own: on top of one arm of the crossguard, and how far that arm goes each way. */
const PERCH = new Vector3(0, 0.0695, 0.072);
const GUARD = { x: 0.0095, z: 0.092, under: 0.0505 };
/** How often one comes to look at the player, in seconds, how far off it may be, how far before the eyes it hovers and for how long. */
const NOSY = [40, 140] as const;
const PEERS = 5;
const BEFORE = 0.5;
const STARES = [2.5, 4] as const;
/** How much of the wind takes it along. */
const BLOWN = 0.25;
/** Where its getting up and its coming down are in the one clip, in seconds. */
const UP = [0, 2.4] as const;
const DOWN = [5.4, 7.6] as const;
const FPS = 30;

const random = Math.random;
/** The land with all that is built on it, so that none fly into a barrow. */
const at = new Vector3();
const height = (x: number, z: number) => footing.ground(at.set(x, 0, z), 0, footing.ground(at, 0, -Infinity) + 1.2);
/** How wide it is to what it flies into, in metres. */
const GIRTH = 0.08;
/** What else takes up room about it, a horse or a foe, and how far a horse's head reaches out ahead of its body, in metres. */
let around: number[] = [];
const HEAD = 0.6;
const near = new Vector3();
/** Puts a point out of every beast in `all`, from the ground to their top and a horse's head ahead of it. */
export function aside(at: Vector3, all: number[], girth = GIRTH): Vector3 {
	for (const e of all) {
		const b = Bulk[e];
		const [low, high] = Hide[e] ? [Hide[e].low, Hide[e].high] : [0, 1.9];
		if (at.y < b.at.y + low - girth || at.y > b.at.y + high + girth) continue;
		const long = b.long ?? 0;
		const ahead = long ? HEAD : 0;
		if (Math.max(Math.abs(at.x - b.at.x), Math.abs(at.z - b.at.z)) > b.r + girth + long + ahead) continue;
		core({ ...b, at: near.set(b.at.x + Math.sin(b.yaw ?? 0) * ahead / 2, b.at.y, b.at.z + Math.cos(b.yaw ?? 0) * ahead / 2), long: long + ahead / 2 }, at, near);
		const [x, z] = [at.x - near.x, at.z - near.z];
		const far = Math.hypot(x, z);
		const room = b.r + girth;
		if (far >= room) continue;
		const [dx, dz] = far > 1e-6 ? [x / far, z / far] : [1, 0];
		[at.x, at.z] = [near.x + dx * room, near.z + dz * room];
	}
	return at;
}
/** Whether a place is within a house, or within all it covers while its plan is not there. */
export const housed = (x: number, z: number): boolean =>
	HAMLET.some(({ block: b }, i) => {
		if (Math.abs(x - b.x) + Math.abs(z - b.z) > b.w + b.d) return false;
		const within = indoors(i, x, z);
		if (within !== null) return within;
		const [dx, dz, c, n] = [x - b.x, z - b.z, Math.cos(b.yaw), Math.sin(b.yaw)];
		return Math.abs(dx * c - dz * n) < b.w / 2 && Math.abs(dx * n + dz * c) < b.d / 2;
	});
/** Where each was last under the open sky. */
const open = new WeakMap<Flight, { x: number; z: number }>();
/** Has one that came into a house be back before it, on its way somewhere else. Whether it had to. */
function ousted(f: Flight): boolean {
	const was = open.get(f);
	if (!housed(f.x, f.z)) {
		if (was) [was.x, was.z] = [f.x, f.z];
		else open.set(f, { x: f.x, z: f.z });
		return false;
	}
	if (!was) return false;
	[f.x, f.z] = [was.x, was.z];
	[f.vx, f.vz] = [-f.vx, -f.vz];
	if (f.mode === 'land') [f.mode, f.t] = ['fly', 0];
	return true;
}
/** Puts one back out of a house, a wall, a tree or a beast, and says whether it had to. */
export function keep(f: Flight): boolean {
	at.set(f.x, f.y, f.z);
	footing.collide(at, GIRTH);
	aside(at, around);
	const moved = Math.abs(at.x - f.x) + Math.abs(at.z - f.z) > 1e-6;
	[f.x, f.z] = [at.x, at.z];
	return ousted(f) || moved;
}
/** Where a foot rests on the ground. */
const ground = (foot: Vector3) => foot.setY(height(foot.x, foot.z));
/** How far from where it meant to set down a bee looks for a flower instead, in metres. */
const SEEKS = 1.2;
/** Bees about the valley by day: neutral, and shy of whoever comes at them. */
export function insects(game: Game, scene: Scene, bed: () => Bed | null = () => null): System {
	const { ecs, feet } = game;
	const { camera } = game.stage;
	let model: { scene: Object3D; clips: Record<Played, AnimationClip> } | null = null;
	let loading = false;
	const bodies = new Map<number, Bee>();
	/** Time not yet played on the rig of one far enough off to be moved only every other frame. */
	const owed = new Map<number, number>();
	const [last, look] = [new Vector3(), new Vector3()];
	const view = new View(camera);
	/** Whether any has been put on screen: the first are wherever they are, or the first sight of one would stop the game. */
	let warm = false;
	let first = true;
	/** Where the blade was the frame before, while it swings. */
	let before: Blade | null = null;
	const { blade: sword, hands } = game;
	const flower = (x: number, z: number) => {
		const flowers = bed();
		return flowers && nearest(flowers, x, z, SEEKS);
	};
	/** Where the feet of one on a flower rest: on its head, as high as it sits. */
	let seat = 0;
	const petals = (foot: Vector3) => foot.setY(seat - STANDS);
	/** How long the player has stood idle; the bee coming to the hilt or on it, and until when; the one come to look, and until when. */
	let idle = 0;
	const draw = ([least, most]: readonly [number, number]) => least + (most - least) * random();
	let patience = draw(IDLE);
	let hilt: { e: number; on: boolean; until: number } | null = null;
	let nosy: { e: number; until: number | null } | null = null;
	let nextNosy = draw(NOSY);
	const [into, out, there] = [new Matrix4(), new Vector3(), new Vector3()];
	/** A point on the sword, in the sword's own, where it is seen in the world. */
	const seen = (local: Vector3, to: Vector3) => {
		sword.updateWorldMatrix(true, false);
		to.copy(local).applyMatrix4(sword.matrixWorld);
		to.x *= game.stage.spread;
		to.y *= game.stage.spread;
		return to.applyMatrix4(camera.matrixWorld);
	};
	/** Where a foot of one on the hilt rests: on top of the guard, or gripping its side. */
	const guard = (foot: Vector3) => {
		into.copy(sword.matrixWorld).invert();
		out.copy(foot).applyMatrix4(into);
		out.z = Math.max(-GUARD.z, Math.min(GUARD.z, out.z));
		if (Math.abs(out.x) < GUARD.x) out.y = PERCH.y;
		else [out.x, out.y] = [Math.sign(out.x) * GUARD.x, Math.max(GUARD.under, Math.min(PERCH.y, out.y))];
		return foot.copy(out).applyMatrix4(sword.matrixWorld);
	};
	const busy = () => !!(hands.move || hands.works || hands.touch || hands.gathers || hands.holding || game.blocking || !hands.armed);
	function alight(e: number): void {
		const b = bodies.get(e)!;
		const f = Insect[e];
		const s = sword.getWorldScale(out).x;
		sword.add(b.root);
		b.root.position.copy(PERCH);
		b.root.rotation.set(0, 0, 0);
		b.root.scale.setScalar(PERCHED / LONG / s);
		b.root.visible = true;
		Object.assign(f, { mode: 'sit', t: 0, sits: 1e9, vx: 0, vy: 0, vz: 0, pitch: 0, bank: 0, yaw: 0, drawn: false });
		hilt = { e, on: true, until: (hilt?.until ?? 0) + PERCHES[0] + (PERCHES[1] - PERCHES[0]) * random() };
	}
	function leave(): void {
		if (!hilt) return;
		const f = Insect[hilt.e];
		const b = bodies.get(hilt.e);
		if (hilt.on && b && f) {
			seen(PERCH, there);
			scene.add(b.root);
			b.root.scale.setScalar(1);
			Object.assign(f, { x: there.x, y: there.y, z: there.z, mode: 'rise', t: 0, yaw: Math.atan2(there.x - camera.position.x, there.z - camera.position.z) });
			wander(f, height, random);
			ousted(f);
		}
		if (f) f.drawn = false;
		hilt = null;
		patience = draw(IDLE);
	}
	/** Brings a bee to the hilt of a player who stands idle long enough, and now and then one to look them in the face. */
	function lure(now: number): void {
		if (hilt && (!bodies.has(hilt.e) || Insect[hilt.e].mode === 'dead')) hilt = null;
		// None follows the player into a house.
		const under = housed(feet.x, feet.z);
		if (under && nosy) Insect[nosy.e].drawn = false;
		if (hilt && (under || (hilt.on && (idle === 0 || now > hilt.until)))) leave();
		if (hilt && !hilt.on) {
			const f = Insect[hilt.e];
			if (idle === 0 || !f.drawn || now > hilt.until) leave();
			else {
				seen(PERCH, there);
				f.to = { x: there.x, y: there.y, z: there.z };
				if (Math.hypot(f.x - there.x, f.y - there.y, f.z - there.z) < ALIGHTS) {
					hilt.until = now;
					alight(hilt.e);
				}
			}
		}
		const nearest = (most: number) => {
			let [best, least] = [-1, most];
			for (const e of bodies.keys()) {
				const f = Insect[e];
				const far = Math.hypot(f.x - feet.x, f.z - feet.z);
				if (f.mode === 'fly' && !f.drawn && far < least) [best, least] = [e, far];
			}
			return best;
		};
		if (!hilt && !under && idle > patience) {
			const e = nearest(CALLS);
			if (e >= 0) {
				if (nosy?.e === e) nosy = null;
				Insect[e].drawn = true;
				hilt = { e, on: false, until: now + 10 };
			}
		}
		if (nosy) {
			const f = Insect[nosy.e];
			if (!f.drawn || (nosy.until !== null && now > nosy.until)) {
				f.drawn = false;
				if (f.mode === 'fly') wander(f, height, random);
				nosy = null;
				nextNosy = now + draw(NOSY);
			} else {
				camera.getWorldDirection(out);
				there.copy(camera.position).addScaledVector(out, BEFORE);
				f.to = { x: there.x, y: there.y - 0.05, z: there.z };
				if (nosy.until === null && Math.hypot(f.x - there.x, f.y - there.y, f.z - there.z) < 0.15) nosy.until = now + STARES[0] + (STARES[1] - STARES[0]) * random();
			}
		} else if (now > nextNosy && !hilt && !under) {
			const e = nearest(PEERS);
			if (e >= 0) {
				Insect[e].drawn = true;
				nosy = { e, until: null };
			} else nextNosy = now + 2;
		}
	}

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/bee.glb'));
		sorted(gltf.scene, new Vector3());
		const of = (name: string) => gltf.animations.find((a) => a.name === name)!;
		// It is moved by its flight, so its body does not go where the clip would take it.
		const still = (clip: AnimationClip) => {
			const c = clip.clone();
			c.tracks = c.tracks.filter((t) => !/^body_jnt[^.]*\.position$/.test(t.name));
			return c;
		};
		const both = still(of('take_off_and_land'));
		const clips = {
			fly: still(of('hover')),
			sit: of('idle'),
			rise: AnimationUtils.subclip(both, 'rise', UP[0] * FPS, UP[1] * FPS, FPS),
			land: AnimationUtils.subclip(both, 'land', DOWN[0] * FPS, DOWN[1] * FPS, FPS),
		};
		let map: Texture | null = null;
		gltf.scene.traverse((o) => {
			const mesh = o as SkinnedMesh;
			if (!mesh.isSkinnedMesh) return;
			map ??= (mesh.material as unknown as { map: Texture }).map;
			mesh.material = surface({ map: map!, smooth: true });
			mesh.frustumCulled = false;
		});
		gltf.scene.updateMatrixWorld(true);
		const [head, body] = ['head_Jnt', 'body_jnt'].map((n) => named(gltf.scene, n)!.getWorldPosition(new Vector3()));
		const size = new Box3().setFromObject(gltf.scene, true).getSize(new Vector3());
		gltf.scene.scale.setScalar(LONG / Math.max(size.x, size.z));
		gltf.scene.rotation.y = -Math.atan2(head.x - body.x, head.z - body.z);
		model = { scene: gltf.scene, clips };
	}

	function make(): void {
		if (!model) return;
		const [a, r] = [random() * Math.PI * 2, COMES[0] + (COMES[1] - COMES[0]) * random()];
		const f = hatch(feet.x + Math.cos(a) * r, feet.z + Math.sin(a) * r, height, random);
		keep(f);
		if (housed(f.x, f.z)) return;
		f.home = { x: f.x, z: f.z };
		f.y = height(f.x, f.z) + STANDS;
		const e = addEntity(ecs);
		addComponent(ecs, e, Insect);
		Insect[e] = f;
		const bee = new Bee(model.scene, model.clips);
		bodies.set(e, bee);
		// Or those far off would all move in the same frame.
		owed.set(e, Math.random() * SELDOM[0][1]);
		scene.add(alone(bee.root));
	}

	function drop(e: number): void {
		if (hilt?.e === e) leave();
		if (nosy?.e === e) nosy = null;
		const b = bodies.get(e)!;
		b.root.removeFromParent();
		b.mixer.stopAllAction();
		bodies.delete(e);
		owed.delete(e);
		removeEntity(ecs, e);
	}

	return (dt, now) => {
		if (!model) {
			if (!loading) void load().catch((e) => console.warn('no bees', e));
			loading = true;
			return;
		}
		const day = heavens.uNight.value < 0.5;
		const all = Array.from(query(ecs, [Insect]));
		for (const e of all) if (!day || Math.hypot(Insect[e].x - feet.x, Insect[e].z - feet.z) > GOES || (Insect[e].mode === 'dead' && Insect[e].t > LIES)) drop(e);
		const blade = game.hands.cutting ? edge(game) : null;
		if (blade && before)
			for (const e of bodies.keys()) {
				const f = Insect[e];
				if (f.mode === 'dead' || hilt?.e === e || !swept(camera.position, before, blade, f, SWATS + LONG / 3, REACH)) continue;
				const far = Math.hypot(f.x - feet.x, f.z - feet.z) || 1;
				swat(f, { x: (f.x - feet.x) / far, z: (f.z - feet.z) / far });
			}
		before = blade;
		around = bulks(game);
		view.look(toured(game));
		for (let n = bodies.size; day && n < COUNT; n++) make();
		const speed = first ? 0 : Math.hypot(feet.x - last.x, feet.z - last.z) / (dt || 1);
		last.set(feet.x, 0, feet.z);
		first = false;
		const threat = { x: feet.x, z: feet.z, speed };
		idle = speed < 0.05 && !busy() ? idle + dt : 0;
		lure(now);
		for (const [e, b] of bodies) {
			const f = Insect[e];
			if (hilt?.on && hilt.e === e) {
				b.pose(f, dt, null, 0, now, guard);
				continue;
			}
			fly(f, dt, height, random, threat, keep, flower);
			if (f.mode === 'fly' || f.mode === 'land') {
				f.x += game.wind.way.x * game.wind.strength * BLOWN * dt;
				f.z += game.wind.way.y * game.wind.strength * BLOWN * dt;
				ousted(f);
			}
			const away = camera.position.distanceTo(look.set(f.x, f.y, f.z));
			b.root.visible = away < SEEN && (!warm || view.has(look, STRAYS));
			if (!b.root.visible) {
				// It goes on from about where it was: nobody saw what it did.
				owed.set(e, Math.min(LAPSE, owed.get(e)! + dt));
				continue;
			}
			b.place(f);
			const grown = Math.min(1, Math.max(0, (away - OWN[0]) / (OWN[1] - OWN[0])));
			const size = PERCHED / LONG + (1 - PERCHED / LONG) * grown;
			b.root.scale.setScalar(size);
			// One sitting stands on legs as much shorter.
			if (f.mode === 'sit') b.root.position.y -= STANDS * (1 - size);
			const late = owed.get(e)! + dt;
			if (late < (SELDOM.find(([far]) => away > far)?.[1] ?? 0)) {
				owed.set(e, late);
				b.root.updateMatrixWorld(true);
				continue;
			}
			owed.set(e, 0);
			// How much of the wind goes across it, from its right.
			const across = (game.wind.way.x * Math.cos(f.yaw) - game.wind.way.y * Math.sin(f.yaw)) * game.wind.strength;
			seat = f.y;
			b.pose(f, late, away < WATCHES ? camera.position : null, across, now, away < PLANTS ? (f.seat ? petals : ground) : null);
		}
		warm ||= bodies.size > 0;
	};
}
