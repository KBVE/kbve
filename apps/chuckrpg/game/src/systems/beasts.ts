import { addComponent, addEntity, removeEntity } from 'bitecs';
import { Frustum, Matrix4, SkinnedMesh, Sphere, Vector3 } from 'three';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { Beast, type Deed, type Who } from '../beast';
import { Coat } from '../blood';
import { part } from '../figures';
import { GIRTH } from '../foe';
import { Body, Enemy, In, Side, Struck, bodies, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { surface } from '../psx';
import { Tile } from '../room';
import { npcdb } from '../rows';
import { Remains } from '../sever';
import { ghost } from '../shadow';
import type { Hall } from '../props';
import { ward } from './guard';
import { dents } from './wear';
import { sorts } from '../sorts';
import { gloss, words } from '../words';

/** How near a hall's middle its beast is there, and how far off it is let go: past the fog from its walls. */
const COMES = 44;
const GOES = 52;
/** How far what it does can be felt, in metres. */
const FELT = 16;
/** How fast each of its blows throws the player, along and up, in metres a second, and how quickly that dies away. */
const THROWS = { toss: [4.5, 4.2], sweep: [5.5, 1.5], charge: [8, 3.4] };
const DRAG = 3.2;
/** What a raised sword leaves of a blow, and of how far it throws. */
const BLOCKED = 0.4;
/** What one of its blows takes of an ally's limb, and how many sword blows of push it has. */
const ALLY = 0.9;
const FORCE = 2.8;
const BROAD = 0.3;
/** How much of their flare the torches have while it does not stir. */
const ASLEEP = 0.75;
/** How much of it they have in a cavern, where one is to see a fire from afar. */
const OPEN = 0.9;
/** How far outside its hall it still goes for the player, in metres. */
const BESIDE = 5;

export const middle = ({ lo, hi }: Hall) => ({ x: (lo.x + hi.x) / 2, z: (lo.z + hi.z) / 2 });

/** What lies in the great halls: it is there when the player is near, and as it was left. */
export function beasts(game: Game): System {
	const { feet, figures, ground, lairs, life, me, pack, shards, warren } = game;
	const { camera, world } = game.stage;
	const { body, clips, outline, scene, skin } = figures.beast;
	/** `down` is whether it lay dead when last looked at, and `era` which of the zone's it is, or null for the player's own. */
	let here: { hall: Hall; e: number; beast: Beast; down: boolean; era: number | null } | null = null;
	const thrown = new Vector3();
	const [view, sphere, seen] = [new Frustum(), new Sphere(new Vector3(), 3.6), new Matrix4()];
	let shakes = 0;

	// Drawn once at the start, or coming near the first would stop the game.
	// So would the first skeleton, which is drawn as it is once there is blood on it.
	for (const blood of [undefined, new Coat()]) {
		const early = sorts(new SkinnedMesh(body.geometry, surface({ map: skin, smooth: true, cut: true, blood })));
		early.bind(body.skeleton, body.bindMatrix);
		early.frustumCulled = early.visible = false;
		world.add(early);
		game.later.push(early);
	}

	function spawn(hall: Hall): void {
		const { ecs } = game;
		const lord = game.host?.lord ?? null;
		const seen = lord?.at(hall.id);
		const left = lairs.get(hall.id);
		const at = seen ?? left?.at ?? middle(hall);
		const figure = clone(scene);
		const beast = new Beast(figure, clips, hall);
		const mesh = part(figure, 'body');
		mesh.material = surface({ map: skin, smooth: true, cut: true, blood: beast.blood });
		mesh.frustumCulled = false;
		const shadow = ghost(outline, figure);
		world.add(figure, shadow);
		beast.resume({ yaw: Math.atan2(feet.x - at.x, feet.z - at.z), gone: 0, health: beast.health, dead: false, ...left, at, ...(seen && { yaw: seen.yaw }) });
		const remains = new Remains(mesh, game.beast.body, game.beast.inside, { mesh: shadow, anatomy: game.beast.outline });
		remains.show(beast.gone);
		if (left?.shed) remains.lose(left.shed);
		const e = addEntity(ecs);
		for (const part of [Struck, Body, Side, In]) addComponent(ecs, e, part);
		[Struck[e], Body[e], Side[e], In[e]] = [beast, remains, 'foe', 'dungeon'];
		here = { hall, e, beast, down: beast.fallen !== null, era: lord?.era ?? null };
		lord?.meets(hall.id, beast, e);
	}

	/** Lets go of it; `kept` is whether it is to be found again as it is. */
	function leave(kept = true): void {
		const { hall, e, beast } = here!;
		if (kept) lairs.set(hall.id, { ...beast.leave(), shed: [...Body[e].shed] });
		game.host?.lord.parts();
		for (const { gore } of Object.values(game.lies)) gore.forget(beast);
		Body[e].dispose();
		beast.dispose();
		removeEntity(game.ecs, e);
		delete Struck[e];
		delete Body[e];
		delete Side[e];
		delete In[e];
		here = null;
	}

	game.keeps.push((save) => {
		if (here) save.lairs = [...save.lairs.filter(([id]) => id !== here!.hall.id), [here.hall.id, { ...here.beast.leave(), shed: [...Body[here.e].shed] }]];
	});

	const felt = (at: Vector3) => Math.max(0, 1 - Math.hypot(at.x - feet.x, at.z - feet.z) / FELT);

	function does(deed: Deed, { beast, e }: NonNullable<typeof here>): void {
		if ('crash' in deed) {
			shards.burst(deed.crash, deed.way, 26, Tile.brick);
			game.bones.splinter(Body[e], deed.crash, deed.way, 7, 0.26, skin);
			shakes = Math.max(shakes, 0.09 * felt(deed.crash));
			return;
		}
		const { on, how, way, harm } = deed;
		if (typeof on === 'string' && on !== 'player') return;
		if (typeof on === 'number') {
			const ally = Enemy[on];
			ally.hit(way, FORCE, ally.middle, e);
			const limb = ally.limbs.find((l) => l.name === (how === 'sweep' ? 'hips' : 'chest'));
			if (limb) ally.cut(limb, ALLY, way);
			return;
		}
		const met = ward(game, way, COSTS[how]);
		const much = !met ? 1 : pack.shield && met !== 'breaks' ? BLOCKED / 2 : BLOCKED;
		if (!life.hurt(pack.soften(harm * much))) return;
		if (!met) dents(game);
		const [along, up] = THROWS[how];
		thrown.copy(way).multiplyScalar(along * much);
		if (much === 1) [feet.rise, feet.grounded] = [up, false];
		game.jolt.set(0.16 * much, 0, (Math.random() < 0.5 ? -1 : 1) * 0.1 * much);
		shakes = Math.max(shakes, 0.04);
	}

	return (dt, now) => {
		const { x, z } = feet;
		const within = here && x > here.hall.lo.x && x < here.hall.hi.x && z > here.hall.lo.z && z < here.hall.hi.z;
		const flare = !within ? (warren.hollow(feet) ? OPEN : 0) : here!.beast.awake ? 1 : ASLEEP;
		game.flare += (flare - game.flare) * (1 - Math.exp(-dt * 1.6));
		if (here && Math.hypot(middle(here.hall).x - feet.x, middle(here.hall).z - feet.z) > GOES) leave();
		if (here && game.host && here.era !== game.host.lord.era) leave(false);
		if (!here) {
			const hall = warren.halls(feet, COMES).find((h) => Math.hypot(middle(h).x - feet.x, middle(h).z - feet.z) < COMES);
			if (hall) spawn(hall);
		}
		if (!here) return;
		const { beast, hall } = here;
		const inside = ({ x, z }: { x: number; z: number }, by = 0) => x > hall.lo.x - by && x < hall.hi.x + by && z > hall.lo.z - by && z < hall.hi.z + by;

		const others = new Map<Who, Vector3>();
		if (game.awake && life.dead === null && inside(feet, beast.awake ? BESIDE : 0)) others.set('player', new Vector3(feet.x, feet.y, feet.z));
		const lord = game.host?.lord ?? null;
		const led = lord?.led() ?? null;
		// Each page judges what it does to its own.
		if (lord && !led) lord.others.forEach(({ x, z }, i) => inside({ x, z }, beast.awake ? BESIDE : 0) && others.set(`other ${i}`, new Vector3(x, 0, z)));
		const allies = bodies(game).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen);
		// They do not wake it, and it does not stay up for them alone.
		if (beast.awake && others.size) for (const e of allies) if (inside(Enemy[e].at)) others.set(e, Enemy[e].at.clone());

		const { does: did } = beast;
		for (const deed of beast.update(dt, others, led)) does(deed, here);
		if (beast.fallen && !here.down) {
			here.down = true;
			pack.news.push(words('news.falls', { name: gloss(npcdb[beast.kind].name) }));
			lairs.set(hall.id, { ...beast.leave(), shed: [...Body[here.e].shed] });
		}
		if (beast.does === 'roar' && beast.t > 0.5 && beast.t < 2.4) shakes = Math.max(shakes, 0.011 * felt(beast.at));
		if (beast.does === 'charge') shakes = Math.max(shakes, 0.012 * felt(beast.at));
		if (beast.does === 'die' && did === 'die' && beast.t > 1.1 && beast.t - dt <= 1.1) shakes = Math.max(shakes, 0.05 * felt(beast.at));

		if (dt && !game.led) {
			feet.x += thrown.x * dt;
			feet.z += thrown.z * dt;
			thrown.multiplyScalar(Math.exp(-dt * DRAG));
			if (life.dead !== null) thrown.setScalar(0);
			beast.shoulder(feet, BROAD);
			ground.collide(feet, BROAD, feet.y);
			for (const e of bodies(game).filter((e) => !Enemy[e].fallen)) {
				beast.shoulder(Enemy[e].at, GIRTH);
				ground.collide(Enemy[e].at, GIRTH, Enemy[e].at.y);
			}
		}
		if (shakes > 1e-4 && dt) {
			game.jolt.x += Math.sin(now * 61) * shakes * 0.5;
			game.jolt.y += Math.sin(now * 47 + 1) * shakes * 0.5;
			shakes *= Math.exp(-dt * 7);
		}
		view.setFromProjectionMatrix(seen.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
		sphere.center.copy(beast.middle);
		beast.figure.visible = view.intersectsSphere(sphere);
	};
}
