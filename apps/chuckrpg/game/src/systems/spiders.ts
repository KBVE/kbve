import { addComponent, addEntity, removeEntity } from 'bitecs';
import { Vector3, type AnimationClip, type Material, type Object3D, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { Coat } from '../blood';
import { cellAt, trail } from '../bounty';
import { wild } from '../cavern';
import { anatomy } from '../cuts';
import { BLOCK, CELL, SPAN, type Spot } from '../dungeon';
import { part } from '../figures';
import { file } from '../files';
import { NUMB } from '../foe';
import { Body, In, Side, Struck, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { COVE } from '../masonry';
import { even } from '../onward';
import { surface } from '../psx';
import { HIGH } from '../room';
import { held } from '../roster';
import { Remains, type Anatomy } from '../sever';
import { ghost } from '../shadow';
import { sorted } from '../sorts';
import { BITE, SEAMS, Spider, VENOM, type Land } from '../spider';
import { View } from '../view';
import type { Warren } from '../warren';
import { ward } from './guard';
import { STEP, floor } from './underfoot';
import { dents } from './wear';

/** How many live about the player; how near and far they come, and past what they are taken away, in metres. */
const COUNT = 2;
const COMES = [10, 20] as const;
const GOES = 30;
/** How long after one is dead another comes, and between two looks for a place for one, in seconds. */
const AGAIN = [45, 100] as const;
const LOOKS = 0.5;
/** None comes nearer than this to where one begins, in metres. */
const START = 14;
/** How many of a hundred hang from the ceiling, where that is no higher than a corridor's. */
const HANGS = 55;
/** Past this, in metres, the fog has it, and how long the dead lie there, in seconds. */
const SEEN = 24;
const LIES = 90;
/** How far from its middle a wall stops it, and how high that is, in metres. */
const GIRTH = 0.28;
const MIDDLE = 0.13;
/** How high up someone it looks for them, and how near to a place it has to come to have got there, in metres. */
const BREAST = 1;
const THERE = 0.3;
/** For how long it keeps to the way it chose, in seconds, how many cells of it are looked along, and how far aside it goes round what is in its way, in metres. */
const KEEPS = 0.25;
const ALONG = 4;
const ASIDE = 1.1;
/** What a raised sword or shield leaves of a bite. */
const BLOCKED = 0.3;

const random = Math.random;

/** What spiders know of a level. */
export function ground(warren: Warren): Omit<Land, 'toward'> & { dry(x: number, z: number, y: number): boolean; toward(from: Vector3, to: Vector3): Spot | null } {
	const land = floor(warren, GIRTH, MIDDLE);
	const open = (x: number, z: number) => warren.laid(Math.floor(x / BLOCK), Math.floor(z / BLOCK)) && warren.open(x, z) && !warren.stair(x, z) && !warren.lift(x, z);
	const [eye, to] = [new Vector3(), new Vector3()];
	return {
		...land,
		step(from, way, far) {
			to.set(from.x + Math.sin(way) * far, from.y, from.z + Math.cos(way) * far);
			warren.footing.collide(to, GIRTH, from.y);
			const [x, z] = [Math.floor(to.x / CELL), Math.floor(to.z / CELL)];
			const y = open(x, z) && !(warren.wade(to) > 0) ? land.ground(to.x, to.z) : Infinity;
			return Math.abs(y - from.y) > STEP ? { x: from.x, y: from.y, z: from.z } : { x: to.x, y, z: to.z };
		},
		clear: (from, to) => !warren.footing.struck(from, eye.set(to.x, to.y + BREAST, to.z)),
		sees: (from, to) => !warren.footing.struck(from, eye.set(to.x, to.y + BREAST, to.z), true),
		toward(from, to) {
			const gets = (p: Spot, near = THERE) => {
				const at = land.reach(from, Math.atan2(p.x - from.x, p.z - from.z), Math.hypot(p.x - from.x, p.z - from.z));
				return Math.hypot(at.x - p.x, at.z - p.z) < near;
			};
			if (gets(to, GIRTH + 0.5)) return to;
			const cells = trail(open, cellAt(from), cellAt(to), (x, z, dx, dz) => even(warren, x, z, dx, dz));
			if (!cells) return null;
			const spots = cells.slice(1, 1 + ALONG).map(([x, z]) => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL }));
			const next = [...spots].reverse().find((p) => gets(p));
			if (next) return next;
			// Something stands in the way: round it by whichever side brings it nearest.
			const goal = spots[0] ?? to;
			let [best, least]: [Spot | null, number] = [null, Infinity];
			for (let i = 0; i < 12; i++) {
				const at = land.reach(from, (i / 12) * Math.PI * 2, ASIDE);
				if (Math.hypot(at.x - from.x, at.z - from.z) < 0.25) continue;
				const far = Math.hypot(at.x - goal.x, at.z - goal.z);
				if (far < least) [best, least] = [at, far];
			}
			return best;
		},
	};
}

/** How high the ceiling is that one can hang from over a place whose floor is at `y`, or null: not one that is high, nor the rounding where it meets a wall. */
export function hung(warren: Warren, { x, y, z }: Spot & { y: number }): number | null {
	return warren.footing.roof!({ x, z }) - y < HIGH + 0.3 && (wild(Math.floor(x / CELL), 0) || floor(warren, COVE, MIDDLE).dry(x, z, y)) ? warren.ceiling({ x, z }) : null;
}

/** Cave spiders in the player's own dungeon: the zone knows of none yet, so there are none where it has the say, nor for an account's character on the way to it. */
export function spiders(game: Game): System {
	const { feet, life, pack, warren } = game;
	const { camera, renderer, world } = game.stage;
	const land = ground(warren);
	const view = new View(camera);
	const all: { e: number; spider: Spider; way: { to: Spot | null; left: number }; lay: number }[] = [];
	const at = new Vector3();
	let kind: { scene: Object3D; clips: AnimationClip[]; skin: Texture; anatomy: Anatomy; inside: Material } | null = null;
	let loading = false;
	let waits = 0;

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/spider.glb'));
		sorted(gltf.scene);
		const body = gltf.scene.getObjectByProperty('isSkinnedMesh', true) as SkinnedMesh;
		body.name = 'body';
		const skin = (body.material as unknown as { map: Texture }).map;
		const made = { scene: gltf.scene, clips: gltf.animations, skin, anatomy: anatomy(body.geometry, body.skeleton, SEAMS), inside: game.kinds.bandit.inside };
		// Drawn once out of sight, or the first to come would stop the game to compile it.
		const blood = new Coat();
		const early = clone(made.scene);
		const mesh = part(early, 'body');
		mesh.material = surface({ map: skin, smooth: true, blood });
		mesh.frustumCulled = false;
		early.position.set(feet.x, -50, feet.z);
		world.add(early);
		await renderer.compileAsync(early, camera, world);
		early.removeFromParent();
		blood.dispose();
		kind = made;
	}

	/** Somewhere for one to come, where the player does not see it do so. */
	function hole(): (Spot & { y: number }) | null {
		const [a, far] = [random() * Math.PI * 2, COMES[0] + (COMES[1] - COMES[0]) * random()];
		const [x, z] = [feet.x + Math.cos(a) * far, feet.z + Math.sin(a) * far];
		if (Math.hypot(x - warren.start.x, z - warren.start.z) < START || !warren.laid(Math.floor(x / SPAN), Math.floor(z / SPAN)) || !warren.open(Math.floor(x / CELL), Math.floor(z / CELL))) return null;
		const y = land.ground(x, z);
		if (!land.dry(x, z, y)) return null;
		return [y + MIDDLE, y + HIGH - MIDDLE].some((h) => view.has(at.set(x, h, z), 0.6) && !warren.footing.struck(camera.position, at, true)) ? null : { x, y, z };
	}

	function spawn({ x, y, z }: Spot & { y: number }): void {
		const { anatomy, clips, inside, scene, skin } = kind!;
		const figure = clone(scene);
		figure.position.set(x, y, z);
		const way = { to: null as Spot | null, left: 0 };
		const own: Land = {
			...land,
			toward(from, to) {
				if (way.left <= 0 || (way.to && Math.hypot(way.to.x - from.x, way.to.z - from.z) < THERE)) [way.to, way.left] = [land.toward(from, to), KEEPS];
				return way.to;
			},
		};
		const spider = new Spider(figure, clips, own, random() * 100 < HANGS ? hung(warren, { x, y, z }) : null);
		const mesh = part(figure, 'body');
		mesh.material = surface({ map: skin, smooth: true, blood: spider.blood });
		mesh.frustumCulled = false;
		const shadow = ghost(mesh, figure);
		world.add(figure, shadow);
		const e = addEntity(game.ecs);
		for (const c of [Struck, Body, Side, In]) addComponent(game.ecs, e, c);
		[Struck[e], Body[e], Side[e], In[e]] = [spider, new Remains(mesh, anatomy, inside, { mesh: shadow, anatomy }), 'foe', 'dungeon'];
		all.push({ e, spider, way, lay: 0 });
	}

	function drop(i: number): void {
		const [{ e, spider }] = all.splice(i, 1);
		for (const { gore } of Object.values(game.lies)) gore.forget(spider);
		Body[e].dispose();
		spider.dispose();
		removeEntity(game.ecs, e);
		for (const c of [Struck, Body, Side, In]) delete c[e];
	}

	function bitten(way: Vector3): void {
		const met = ward(game, way, COSTS.bite);
		const much = met ? BLOCKED : 1;
		if (!life.hurt(pack.soften(BITE * much))) return;
		if (!met) {
			dents(game);
			if (!life.shuns(VENOM)) game.boons.ails.set('venom', { ...VENOM });
		}
		game.jolt.set(0.06 * much, 0, (random() < 0.5 ? -1 : 1) * 0.05 * much);
	}

	return (dt) => {
		if (game.host || (game.apart && held(game))) {
			while (all.length) drop(0);
			return;
		}
		if (!kind) {
			if (!loading) void load().catch((e) => console.warn('no spiders', e));
			loading = true;
			return;
		}
		view.look();
		waits -= dt;
		const prey = game.awake && life.dead === null ? feet : null;
		for (let i = all.length - 1; i >= 0; i--) {
			const s = all[i];
			const { spider, way } = s;
			if (Math.hypot(spider.at.x - feet.x, spider.at.z - feet.z) > GOES) {
				drop(i);
				continue;
			}
			way.left -= dt;
			const bite = spider.update(dt * (game.numb.has(spider) ? NUMB : 1), prey && at.copy(prey));
			if (bite) bitten(bite);
			if (spider.fallen && !s.lay) waits = Math.max(waits, AGAIN[0] + (AGAIN[1] - AGAIN[0]) * random());
			if (spider.fallen) s.lay += dt;
			const middle = spider.middle;
			const away = camera.position.distanceTo(middle);
			const seen = away < SEEN && view.has(middle, 0.7);
			if (s.lay > LIES && !seen) {
				drop(i);
				continue;
			}
			spider.figure.visible = seen;
		}
		if (dt > 0 && waits <= 0 && all.filter((s) => !s.spider.fallen).length < COUNT) {
			waits = LOOKS;
			const to = hole();
			if (to) spawn(to);
		}
	};
}
