import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { AnimationClip, Bone, BoxGeometry, Group, Matrix4, Mesh, MeshBasicMaterial, Object3D, PerspectiveCamera, Scene, Skeleton, SkinnedMesh, Texture, Vector3 } from 'three';
import { afterEach, vi } from 'vitest';
import { Arrows } from '../arrows';
import { Brands } from '../brands';
import { barred } from '../closing';
import type { Leaf } from '../doorways';
import { Foe } from '../foe';
import { Body, Bulk, Enemy, Folk, In, Side, type Game } from '../game';
import { furnished, goods } from '../household';
import PLANS from '../houses.json';
import { Drops } from '../loot';
import { Place } from '../place';
import { surface as paints } from '../psx';
import { body } from '../skeleton.fixture';
import { HAMLET, footing, founded, type Stand } from '../valley';
import { RADIUS, Walker } from '../walker';
import { Warren } from '../warren';
import { attack } from './attack';
import { blocks } from './crowd';
import { doorways } from './doorways';
import { surface } from './surface';

/** Takes whatever is asked of a graphics card, and does nothing. */
export const card: never = new Proxy(() => {}, { get: (_, name) => (name === Symbol.toPrimitive ? () => 0 : name === 'then' ? undefined : card), apply: () => card, set: () => true }) as never;
vi.stubGlobal('Worker', class { postMessage() {} });
vi.stubGlobal('document', card);
vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		setMeshoptDecoder() {
			return this;
		}
		loadAsync = async () => {
			const spine = Object.assign(new Bone(), { name: 'spine_02_x' });
			spine.position.set(0, 1.28, -0.02);
			const reins = ['cc_rein_l', 'cc_rein_r'].map((name) => Object.assign(new Bone(), { name }));
			return {
				scene: new Group().add(spine, ...reins, new Mesh(new BoxGeometry(), new MeshBasicMaterial({ map: new Texture() }))),
				animations: ['Idle', 'Eat', 'Walk', 'Trot', 'Canter', 'Gallop'].map((name) => new AnimationClip(name, 1, [])),
			};
		};
	},
}));
// Nobody here came out of a den or a camp.
vi.mock('./foes', async (real) => ({ ...(await real<typeof import('./foes')>()), home: () => 'here' }));

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`../stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
afterEach(() => {
	for (const c of [Body, Bulk, Enemy, Folk, In, Side]) c.length = 0;
});

export const DT = 1 / 30;
export type At = { x: number; y: number; z: number };
/** The valley at an hour, with the player and those who go with them where they are put, the doors, and the ways of them all as the page has them. */
export async function valley(hours: number, at: At, own: At[], yaw = 0, seed = 3) {
	const stage = { renderer: card, camera: new PerspectiveCamera(), world: new Scene(), view: null, show() {} } as unknown as Game['stage'];
	(stage as { home: Place }).home = new Place(stage.world, card);
	const warren = new Warren(seed);
	const paint = paints({ map: new Texture() });
	const lie = { arrows: new Arrows(paint, warren.footing), brands: new Brands(stage.world, warren.footing, { stick: paint, fire: paint }, new Matrix4()), drops: new Drops(warren.footing), dropped: [], ground: warren.footing, struck: () => null };
	const ecs = createWorld();
	const stands = (side?: 'ally' | 'foe') => {
		const e = addEntity(ecs);
		for (const part of [Body, Enemy, Side, In]) addComponent(ecs, e, part);
		const figure = body();
		const skin = new SkinnedMesh();
		skin.skeleton = new Skeleton([]);
		figure.add(skin);
		const foe = (Enemy[e] = new Foe(figure, new AnimationClip('idle', 1, [])));
		foe.level = footing;
		In[e] = 'valley';
		if (side) Side[e] = side;
		return { e, foe };
	};
	const allies = own.map(() => stands('ally'));
	const game = {
		...lie, ecs, warren, stage, walls: new Texture(card), stuff: paint, me: { yaw, pitch: 0 }, feet: new Walker(0, 0, warren.footing), realm: { in: false }, pack: { news: [], kept: { grids: {} } }, hands: {}, legs: {}, speaks: {}, desk: {}, altar: {}, lies: {}, keeps: [], self: [new Object3D()], hours, homely: 0, fires: [], north: 0,
		chambers: { hang: () => new Object3D(), ajar: () => 0 }, resumes: { north: 0, outside: { drops: [], at } }, marches: new Set(), astride: new Set(), entrances: new Map(), life: { dead: null }, awake: true, minions: [], hounds: [], blazes: [], fellows: [], trains: [], eyes: [], ajar: new Set(), host: null, claims: [], crossed: false, kneels: false, pace: 1,
		strides: new Vector3(), herd: [], lying: { near: () => false, mine: () => true, open: () => true },
	} as unknown as Game;
	const above = surface(game, () => {});
	above.begin({ ...at, yaw });
	allies.forEach(({ foe }, n) => foe.at.set(own[n].x, own[n].y, own[n].z));
	const hung = new Scene();
	const swings = doorways(game, hung, () => true);
	await new Promise((done) => setTimeout(done));
	/** How far a leaf has swung from where it shuts. */
	const swung = (l: Leaf) => Math.abs(hung.children[0].children.find((o) => o.position.x === l.x && o.position.z === l.z)!.rotation.y - l.shut);
	const fights = attack(game, 'valley');
	const { feet } = game;
	/** A frame, in which the player walks toward somewhere. */
	const frame = (to?: { x: number; z: number }) => {
		swings(DT, 0);
		const was = { x: feet.x, y: feet.y, z: feet.z };
		const far = to ? Math.hypot(to.x - feet.x, to.z - feet.z) : 0;
		const way = to && far > 0.05 ? [((to.x - feet.x) / far) * 0.5, ((to.z - feet.z) / far) * 0.5] : [0, 0];
		game.strides.set(way[0], 0, way[1]);
		if (far > 0.05) game.me.yaw = Math.atan2(-way[0], -way[1]);
		feet.step(DT, way[0], way[1], blocks(game, feet, far <= 0.05));
		barred(was, feet, RADIUS, game.hours, game.ajar);
		game.stage.camera.position.set(feet.x, feet.y + 1.6, feet.z);
		game.stage.camera.rotation.set(0, game.me.yaw, 0);
		game.stage.camera.updateMatrixWorld();
		fights(DT, 0);
		above.without(DT, 0);
	};
	const run = (seconds: number, to?: { x: number; z: number }, each = () => {}) => {
		for (let t = 0; t < seconds; t += DT) (frame(to), each());
	};
	return { above, allies, frame, game, run, stands, swung };
}
