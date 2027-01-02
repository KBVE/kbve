import { AnimationMixer, DoubleSide, Group, Mesh, Quaternion, Vector3, type AnimationAction, type AnimationClip, type Object3D, type Scene, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { STILL, heavens, shadeOf } from '../day';
import { settles } from '../resting';
import type { Game, System } from '../game';
import { named } from '../bee';
import { felled } from '../felling';
import { file } from '../files';
import { INKED, inkAt, inks } from '../gear';
import { Shards } from '../shards';
import { Falling, carried, whole } from '../spill';
import { BOWL, CLIPS, along, depart, live, robin, roosting, type Clip, type Home, type Land, type Robin, type Spot, type Threat, type Trip } from '../bird';
import { eggs, forest, nestPage, woven, type Nest } from '../nest';
import { surface } from '../psx';
import { casts as shades } from '../shadow';
import { sorted } from '../sorts';
import { flooded, footing, road } from '../valley';

/** How many there are about the player; how near and far they come, and past what they are taken away, in metres. */
const COUNT = 5;
const COMES = [9, 24] as const;
const GOES = 45;
/** Past this, in metres, one is too small to be seen. */
const SEEN = 40;
/** Past this, in metres, its body moves every other frame; and up to this it throws a shadow. */
const HALF = 9;
const SHADES = 14;
/** How much larger than life it is, or at this many lines it would hardly be seen. */
const SIZE = 2;
/** How wide it is to what it might stand in, in metres, and how far from the road's middle it still finds bare ground. */
const GIRTH = 0.17;
const BARE = 1.5;
/** How high over the ground its way has to be to pass over what stands there, in metres. */
const OVER = 7;
/** How near the player is for it to turn its head to them, in metres, and how far it turns, in radians. */
const WATCHES = 6;
const TURNS = 0.8;
const FADES = 0.12;
/** How many nests about the player have a robin in them by night, and how near one is that a robin goes to, in metres. */
const NESTS = 6;
const NIGH = 60;
/** From how much of the night on the first goes to its nest, and the last, 0 to 1. */
const DUSK = [0.3, 0.6] as const;
/** How long after someone comes to a place its robins may still be put in their nests unseen, in seconds. */
const COMING = 6;
/** How far before its nest one comes down that cannot fly right to it, and how near that is, in metres. */
const BEFORE = 2.2;
/** How far its head is turned back and how far down it is, asleep, in radians, how much rounder it is then, and how fast and deep it breathes. */
const ASLEEP = { back: 2.2, down: 0.4, round: 0.1, breath: 1.7, deep: 0.018 };

const random = Math.random;
const at = new Vector3();
const ground = (x: number, z: number) => footing.ground(at.set(x, 0, z), 0, -Infinity);
/** Whether nothing stands there, nor over it, nor water. */
export function free(x: number, z: number): boolean {
	if (flooded(x, z) > 0) return false;
	const low = ground(x, z);
	if (footing.ground(at, 0, Infinity) > low + 0.05) return false;
	at.set(x, low, z);
	footing.collide(at, GIRTH);
	return Math.abs(at.x - x) + Math.abs(at.z - z) < 1e-6;
}
/** Whether a way that high and wide goes into nothing. */
export function clear(from: Spot, to: Spot, open = free, every = 1): boolean {
	const far = Math.hypot(to.x - from.x, to.z - from.z);
	return clears({ from, to, high: 0.8 + far * 0.1, wide: 0, long: 1, t: 0 }, open, every);
}
/** Whether a flight goes into nothing, looked at so often, in metres. */
export function clears(trip: Trip, open = free, every = 1): boolean {
	const far = Math.hypot(trip.to.x - trip.from.x, trip.to.z - trip.from.z) / every;
	for (let i = 1; i < far; i++) {
		const p = along(trip, i / far);
		if (p.y < ground(p.x, p.z) + OVER && !open(p.x, p.z)) return false;
	}
	return true;
}
/** Somewhere between so near and so far of a place, on the bare road if that is near enough. */
export function spot(about: { x: number; z: number }, [least, most]: readonly [number, number], dice = random): Spot {
	let found = { x: about.x, z: about.z };
	for (let i = 0; i < 24; i++) {
		const [a, r] = [dice() * Math.PI * 2, least + (most - least) * dice()];
		const [x, z] = [about.x + Math.cos(a) * r, about.z + Math.sin(a) * r];
		found = { x: i < 16 ? road(z) + (dice() * 2 - 1) * BARE : x, z };
		const far = Math.hypot(found.x - about.x, found.z - about.z);
		if (far >= least && far <= most && free(found.x, found.z)) break;
	}
	return { ...found, y: ground(found.x, found.z) };
}
/** The seat in a nest: along what it is built against, or its tail would be in that. */
const seat = ({ x, y, z, out, own }: Nest): Home => ({ x, y: y + BOWL.sits, z, out, yaw: Math.atan2(out.x, out.z) + (own < 0.5 ? 1 : -1) * 1.1 });
const land: Land = {
	ground,
	free,
	way(from, home) {
		const front = { x: home.x + home.out.x * BEFORE, z: home.z + home.out.z * BEFORE };
		const near = Math.hypot(from.x - front.x, from.z - front.z) < 1;
		// What it is built against is by its last metre.
		const short = { x: home.x + home.out.x * 0.9, y: home.y, z: home.z + home.out.z * 0.9 };
		return near || clear(from, short) ? home : { ...front, y: ground(front.x, front.z) };
	},
	goal(from, threat) {
		let to = spot(threat ?? from, threat ? [12, 28] : [4, 18]);
		for (let i = 0; i < 6 && !clear(from, to); i++) to = spot(threat ?? from, threat ? [12, 28] : [4, 18]);
		return to;
	},
};

const [held, back, turn, bow, up, side] = [new Quaternion(), new Quaternion(), new Quaternion(), new Quaternion(), new Vector3(0, 1, 0), new Vector3()];

/** One robin as it is drawn. */
class Body {
	readonly root = new Group();
	readonly mixer: AnimationMixer;
	readonly skins: SkinnedMesh[] = [];
	private readonly shades: Object3D[];
	owed = 0;
	private readonly plays: Record<Clip, AnimationAction>;
	private readonly head: Object3D;
	private was: Clip = 'idle';
	private looks = 0;
	private breathes = random() * 6;

	constructor(model: Object3D, clips: AnimationClip[]) {
		this.root.add(clone(model));
		this.root.rotation.order = 'YXZ';
		this.root.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && this.skins.push(o as SkinnedMesh));
		this.shades = this.skins.map(shadeOf);
		this.head = named(this.root, 'Head')!;
		this.mixer = new AnimationMixer(this.root);
		this.plays = Object.fromEntries(clips.map((c) => [c.name, this.mixer.clipAction(c).setEffectiveTimeScale(CLIPS[c.name as Clip].rate)])) as Record<Clip, AnimationAction>;
		this.plays.idle.play();
	}

	set casts(is: boolean) {
		for (const s of this.shades) s.visible = is;
	}

	pose(b: Robin, dt: number, eye: Vector3 | null): void {
		// The same clip again goes round on its own.
		if (b.clip !== this.was) {
			const next = this.plays[b.clip];
			next.reset().play();
			this.plays[this.was].crossFadeTo(next, FADES, false);
			this.was = b.clip;
		}
		this.mixer.update(dt);
		const want = eye && b.mode === 'stand' ? Math.atan2(eye.x - b.x, eye.z - b.z) - b.yaw : 0;
		const near = Math.max(-TURNS, Math.min(TURNS, Math.atan2(Math.sin(want), Math.cos(want))));
		this.looks += (near * (1 - b.sleeps) - this.looks) * (1 - Math.exp(-dt * 9));
		const deep = b.sleeps * b.sleeps * (3 - 2 * b.sleeps);
		const breath = deep * ASLEEP.deep * Math.sin((this.breathes += dt * ASLEEP.breath));
		this.root.scale.set(1 + deep * ASLEEP.round + breath, 1 + breath, 1);
		const back_ = this.looks + deep * ASLEEP.back;
		if (Math.abs(back_) < 1e-3) return;
		this.head.parent!.updateWorldMatrix(true, false);
		this.head.parent!.getWorldQuaternion(held);
		back.copy(held).invert();
		this.head.quaternion.premultiply(back.multiply(turn.setFromAxisAngle(up, back_)).multiply(bow.setFromAxisAngle(side.set(Math.cos(b.yaw), 0, -Math.sin(b.yaw)), deep * ASLEEP.down)).multiply(held));
	}
}

/** Robins about the valley: by day they hop along the road, and are off when anyone comes too near; by night they sleep in their nests, which `built` gives with those in the trees. */
export function birds(game: Game, scene: Scene, built: readonly Nest[]): System {
	const { feet } = game;
	const { camera } = game.stage;
	let model: { scene: Object3D; clips: AnimationClip[] } | null = null;
	let loading = false;
	const flock = new Map<Robin, Body>();
	const last = new Vector3();
	let since = 0;
	let nests: Nest[] = [];
	let first = true;
	let ticks = 0;
	const straw = surface({ map: nestPage(), open: STILL });
	/** The nests that are drawn, and whose each is. */
	const shown = new Map<string, Mesh>();
	const owners = new Map<string, Robin>();
	/** Those that have come down, and those on their way. */
	const fallen = new Map<string, { mesh: Mesh; fall: Falling; n: Nest }>();
	const shells = new Shards(inks(), INKED);
	scene.add(shells.mesh);
	game.later.push(shells.mesh);
	// One from the start, so that it is compiled with the rest.
	const early = new Mesh(woven(4, 1), straw);
	early.position.y = -99;
	scene.add(early);

	/** The nests about the player, the nearest first; draws those that are near enough to be seen. */
	function about(): Nest[] {
		const far = (n: Nest) => Math.hypot(n.x - feet.x, n.z - feet.z);
		const near = [...built, ...forest()].filter((n) => far(n) < NIGH && !(n.on && carried(n))).sort((a, b) => far(a) - far(b));
		const seen = new Set(near.filter((n) => far(n) < SEEN).map(({ id }) => id));
		for (const [id, mesh] of shown) {
			if (seen.has(id)) continue;
			mesh.removeFromParent();
			mesh.geometry.dispose();
			shown.delete(id);
		}
		for (const n of near) {
			if (!seen.has(n.id) || shown.has(n.id)) continue;
			const mesh = shades(new Mesh(woven(eggs(n), 1 + Math.floor(n.own * 4096)), straw));
			mesh.position.set(n.x, n.y, n.z);
			mesh.rotation.y = n.own * 6;
			scene.add(mesh);
			shown.set(n.id, mesh);
		}
		return near;
	}

	/** Has the nests of trees and boughs that are cut come down, and the robins in them be off. */
	function shaken(near: Nest[], threat: Threat, dt: number): void {
		for (const n of near) {
			if (!n.on) continue;
			const by = carried(n);
			const b = owners.get(n.id);
			if (b && (by || felled.struck.has(n.on[0]))) {
				if (by) {
					b.home = null;
					owners.delete(n.id);
				}
				if (b.mode === 'roost' || (by && b.trip && 'yaw' in b.trip.to)) depart(b, land.goal(b, threat), true, random);
			}
			const mesh = shown.get(n.id);
			if (!by || !mesh) continue;
			shown.delete(n.id);
			if (by === 'gone') {
				mesh.removeFromParent();
				mesh.geometry.dispose();
			} else fallen.set(n.id, { mesh, n, fall: new Falling(n, mesh.rotation.y, footing) });
		}
		felled.struck.clear();
		for (const [id, { mesh, fall, n }] of fallen) {
			if (fall.update(dt, carried(n))) {
				const count = eggs(n);
				const kept = whole(count, random);
				const { x, y, z } = fall.at;
				if (kept) game.drops.spill({ x, z }, y + 0.1, [{ ref: 'egg', count: kept }]);
				shells.floor = ground(x, z);
				if (kept < count) shells.burst(fall.at, up, 5 * (count - kept), inkAt('linen'), 0.35);
				mesh.geometry.dispose();
				mesh.geometry = woven(0, 1 + Math.floor(n.own * 4096));
			}
			mesh.position.copy(fall.foot());
			mesh.quaternion.copy(fall.turn);
			if (Math.hypot(fall.at.x - feet.x, fall.at.z - feet.z) < SEEN) continue;
			mesh.removeFromParent();
			mesh.geometry.dispose();
			fallen.delete(id);
		}
		shells.update(dt, camera.position);
	}

	/** Has robins go to the nests about the player as night falls, and those there already be asleep in them. */
	function nestle(near: Nest[], night: number, anew: boolean): void {
		for (const [id, b] of owners) if (!flock.has(b) || !b.home) owners.delete(id);
		const free = near.filter((n) => !owners.has(n.id)).slice(0, Math.max(0, NESTS - owners.size));
		for (const n of free) {
			if (night < DUSK[0] + (DUSK[1] - DUSK[0]) * n.own) continue;
			const home = seat(n);
			const [b] = [...flock.keys()].filter((r) => !r.home && !r.leaves && r.mode !== 'fly' && Math.hypot(r.x - n.x, r.z - n.z) < NIGH).sort((p, q) => Math.hypot(p.x - n.x, p.z - n.z) - Math.hypot(q.x - n.x, q.z - n.z));
			if (b) b.home = home;
			// None is seen to come from nowhere.
			else if (anew || Math.hypot(n.x - feet.x, n.z - feet.z) > SEEN) add(roosting(home, random));
			else continue;
			owners.set(n.id, b ?? [...flock.keys()].at(-1)!);
			return;
		}
	}
	function add(b: Robin): void {
		const body = new Body(model!.scene, model!.clips);
		flock.set(b, body);
		scene.add(settles(body.root));
	}

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/robin.glb'));
		sorted(gltf.scene, new Vector3());
		gltf.scene.traverse((o) => {
			const mesh = o as SkinnedMesh;
			if (!mesh.isSkinnedMesh) return;
			mesh.material = surface({ map: (mesh.material as unknown as { map: Texture }).map, smooth: true });
			// Each feather is one sheet.
			mesh.material.side = DoubleSide;
			mesh.frustumCulled = false;
		});
		gltf.scene.scale.multiplyScalar(SIZE);
		model = { scene: gltf.scene, clips: gltf.animations };
	}

	function drop(b: Robin): void {
		const body = flock.get(b)!;
		body.root.removeFromParent();
		body.mixer.stopAllAction();
		for (const s of body.skins) s.skeleton.dispose();
		flock.delete(b);
	}

	return (dt) => {
		if (!model) {
			if (!loading) void load().catch((e) => console.warn('no robins', e));
			loading = true;
			return;
		}
		early.visible = false;
		const night = heavens.uNight.value;
		const day = night < DUSK[0];
		const near = ticks % 15 ? nests : (nests = about());
		const jumped = first ? 0 : Math.hypot(feet.x - last.x, feet.z - last.z);
		const speed = jumped / (dt || 1);
		last.copy(feet);
		// Someone who has just come finds them asleep.
		since = first || jumped > GOES ? 0 : since + dt;
		first = false;
		ticks++;
		const threat: Threat = { x: feet.x, z: feet.z, speed };
		shaken(near, threat, dt);
		// One a frame, as finding it somewhere to stand is work.
		if (day && flock.size < COUNT) add(robin(spot(feet, COMES), random));
		if (day) {
			for (const b of owners.values()) b.home = null;
			owners.clear();
		} else nestle(near.filter((n) => !n.on || !carried(n)), night, since < COMING);
		let i = 0;
		for (const [b, body] of flock) {
			i++;
			// Those that found no nest, and by day those that are too many.
			b.leaves ||= b.mode !== 'roost' && (day ? i > COUNT : night > DUSK[1] && !b.home);
			if (!live(b, dt, land, random, threat) || Math.hypot(b.x - feet.x, b.z - feet.z) > (b.home ? NIGH : GOES)) {
				drop(b);
				continue;
			}
			const { root } = body;
			root.position.set(b.x, b.y, b.z);
			root.rotation.set(b.pitch, b.yaw, b.bank);
			const away = camera.position.distanceTo(root.position);
			root.visible = away < SEEN;
			body.casts = away < SHADES;
			body.owed += dt;
			if (!root.visible || (away > HALF && (ticks + i) % 2)) continue;
			body.pose(b, body.owed, away < WATCHES ? camera.position : null);
			body.owed = 0;
		}
	};
}
