import { addComponent, addEntity, removeComponent, removeEntity } from 'bitecs';
import { Frustum, Matrix4, Sphere, TextureLoader, Vector3, type AnimationClip, type Material, type Object3D, type Scene, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { belongings } from '../belongings';
import { notes } from '../leavings';
import { Coat } from '../blood';
import { DENS, keeps } from '../den';
import { part } from '../figures';
import { NUMB } from '../foe';
import { file } from '../files';
import { Body, Bulk, Carries, Enemy, In, Side, Struck, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { clear, clearance, seekReach } from '../horse';
import { ABOUT } from '../day';
import { CASTS } from '../shadow';
import type { Pack } from '../pack';
import { toggle } from '../menu';
import { surface } from '../psx';
import { npcdb } from '../rows';
import { anatomy, known } from '../cuts';
import { Round } from '../search';
import { Remains, type Anatomy } from '../sever';
import { ground, walls } from '../valley';
import { maim } from '../online/foes';
import type { Husk } from '../hound';
import { REROUTES, SEAMS, Wolf, type Prey } from '../wolf';
import { exposed } from './folk';
import { company, sheds } from './foes';
import { ward } from './guard';
import { sorted } from '../sorts';
import { dents } from './wear';
import { gloss } from '../words';

/** How near their den the player comes before they are there, and how far off they are let go, in metres. */
const COMES = 95;
const GOES = 110;
/** How far off a pack may be put down where it keeps, in metres: nearer it comes there from its den. */
const UNSEEN = 85;
/** How near another of its pack has to be to hear one that has found someone, in metres. */
const HEARS = npcdb['timber-wolf'].behavior.call_for_help_radius;
/** How long the dead lie before others have the den, in seconds, while the player is away. */
const RETURNS = 900;
/** How far off the dead and all that came off them are let go, in metres, and how near where one lay it is taken for the same. */
const LEFT = 200;
const SAME = 3;
/** What a raised sword or shield leaves of a bite. */
const BLOCKED = 0.3;
/** How hard a bite throws an ally, and what it takes of the limb it closes on. */
const SHAKES = 1.4;
const TEARS = 0.6;
const BITTEN = ['shin_l', 'shin_r', 'forearm_l', 'forearm_r'];
/** How wide one is to others, how far it reaches ahead and behind, and how hard it is to move. */
const BODY = { r: 0.3, long: 0.45, weight: 1.6 };
/** The coat each of the pack wears, by its place in it. */
const COATS = ['', 'dark', 'arctic'];

interface Shown {
	wolf: Wolf;
	e: number;
	/** Its place among the wolves of every den. */
	i: number;
	den: number;
	/** Whether it throws a shadow in the sun: only near enough to fall on the sun's map. */
	casts: boolean;
}

/** What a dead wolf has to give, the first time it is skinned. */
export function pelt(game: Game, e: number): Pack {
	if (Carries[e]) return Carries[e];
	addComponent(game.ecs, e, Carries);
	notes((Carries[e] = belongings('timber-wolf', `${e} ${Math.floor(game.hours)}`)));
	return Carries[e];
}

/** Opens what is left on one whose skin is off. */
export function skins(game: Game, e: number): void {
	const theirs = pelt(game, e);
	toggle(game, { pack: theirs, name: gloss(npcdb['timber-wolf'].name), e, dead: true, after: () => notes(theirs) });
}

/** Has the skin be good for nothing. */
export function ruins(game: Game, e: number): void {
	const theirs = pelt(game, e);
	theirs.take('wolf-pelt');
	notes(theirs);
}

/** The wolves of the woods: a pack about each den, there while the player is near. */
export function wolves(game: Game, scene: Scene): System {
	const { feet, life, pack } = game;
	const { camera, renderer } = game.stage;
	let kind: { scene: Object3D; clips: AnimationClip[]; coats: Texture[]; anatomy: Anatomy; inside: Material } | null = null;
	let loading = false;
	let shown: Shown[] = [];
	/** The dead whom neither the zone nor their den has any more. */
	let left: Shown[] = [];
	/** The dens whose pack is there, and the first of each among all wolves. */
	const out = new Set<number>();
	const firsts = DENS.map((_, d) => DENS.slice(0, d).reduce((n, { many }) => n + many, 0));
	/** When each was killed, by its place among them all. */
	const slain = new Map<number, number>((game.resumes?.outside?.wolves ?? []).map((i) => [i, 0]));
	let clock = 0;
	const [view, sphere, seen] = [new Frustum(), new Sphere(new Vector3(), 1.4), new Matrix4()];

	game.keeps.push(({ outside }) => {
		if (outside) outside.wolves = [...slain.keys()];
	});

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/wolf.glb'));
		await known('wolf', gltf);
		sorted(gltf.scene);
		const body = gltf.scene.getObjectByName('wolf') as SkinnedMesh;
		body.name = 'body';
		const skin = (body.material as unknown as { map: Texture }).map;
		const others = await Promise.all(
			COATS.slice(1).map(async (coat) => {
				const t = await new TextureLoader().loadAsync(file(`models/wolf-${coat}.png`));
				[t.flipY, t.colorSpace, t.magFilter, t.minFilter, t.wrapS, t.wrapT] = [skin.flipY, skin.colorSpace, skin.magFilter, skin.minFilter, skin.wrapS, skin.wrapT];
				return t;
			}),
		);
		const made = { scene: gltf.scene, clips: gltf.animations, coats: [skin, ...others], anatomy: anatomy(body.geometry, body.skeleton, SEAMS), inside: game.kinds.bandit.inside };
		// Drawn once out of sight, or the first to come out of the trees would stop the game to compile it.
		const figure = clone(made.scene);
		const mesh = part(figure, 'body');
		const blood = new Coat();
		mesh.material = surface({ map: skin, smooth: true, blood });
		mesh.frustumCulled = false;
		figure.position.set(feet.x, -50, feet.z);
		scene.add(figure);
		await renderer.compileAsync(figure, camera, scene);
		figure.removeFromParent();
		blood.dispose();
		kind = made;
		game.wolves = { scene, dead: () => [...shown, ...left].map((s) => s.wolf).filter((w) => w.fallen), takes, bears: (coat, gone) => husk(coat % COATS.length, gone) };
	}

	/** A body in one of the coats, with what it has lost. */
	function shape(coat: number, blood: Coat): { figure: Object3D; body: Remains } {
		const { anatomy, coats, inside, scene: rig } = kind!;
		const figure = clone(rig);
		const mesh = part(figure, 'body');
		mesh.material = surface({ map: coats[coat], smooth: true, blood });
		mesh.frustumCulled = false;
		return { figure, body: new Remains(mesh, anatomy, inside) };
	}

	function husk(coat: number, gone: number): Husk {
		const blood = new Coat();
		const { body, figure } = shape(coat, blood);
		body.show(gone);
		return { figure, clips: kind!.clips, blood, gone, coat, body };
	}

	/** Those who got up from where they lay, by their place among all, until the zone has another in their place. */
	const risen = new Set<number>();
	/** Gives up a dead one as it lies. */
	function takes(wolf: Wolf): Husk {
		const s = [...shown, ...left].find((s) => s.wolf === wolf)!;
		const { e, i } = s;
		const body = Body[e];
		risen.add(i);
		slain.set(i, clock);
		shown = shown.filter((o) => o !== s);
		left = left.filter((o) => o !== s);
		sheds(game, e);
		for (const { gore } of Object.values(game.lies)) gore.forget(wolf);
		wolf.yields();
		wolf.figure.visible = true;
		forgets(e);
		return { figure: wolf.figure, clips: kind!.clips, blood: wolf.blood, gone: wolf.gone, coat: (i - firsts[denOf(i)]) % COATS.length, body };
	}

	/** Which den the `i`th of all wolves has. */
	const denOf = (i: number) => firsts.filter((first) => first <= i).length - 1;

	function bear(i: number): Shown {
		const { clips } = kind!;
		const d = denOf(i);
		const n = i - firsts[d];
		const den = { ...keeps(d, game.hours) };
		const from = !game.flock && Math.hypot(den.x - feet.x, den.z - feet.z) < UNSEEN ? DENS[d] : den;
		const land = { ground: (x: number, z: number) => ground({ x, z }), clear, round: new Round(seekReach, REROUTES), clearance, walls };
		const blood = new Coat();
		const { body, figure } = shape(n % COATS.length, blood);
		const a = (n / DENS[d].many) * Math.PI * 2;
		figure.position.set(from.x + Math.sin(a) * 2.5, 0, from.z + Math.cos(a) * 2.5);
		figure.rotation.y = a + Math.PI / 2;
		const wolf = new Wolf(figure, clips, den, a, land, Math.random, blood);
		scene.add(figure);
		const e = addEntity(game.ecs);
		for (const c of [Struck, Body, Side, In, Bulk]) addComponent(game.ecs, e, c);
		[Struck[e], Body[e], Side[e], In[e]] = [wolf, body, 'foe', 'valley'];
		Bulk[e] = { at: wolf.at, ...BODY, yaw: wolf.yaw };
		const one = { wolf, e, i, den: d, casts: false };
		shown.push(one);
		return one;
	}

	function spawn(d: number): void {
		out.add(d);
		for (let n = 0; n < DENS[d].many; n++) if (!slain.has(firsts[d] + n)) bear(firsts[d] + n);
	}

	function leave(d: number): void {
		out.delete(d);
		drop((s) => s.den === d);
	}

	function remove({ wolf, e }: Shown): void {
		sheds(game, e);
		for (const { gore } of Object.values(game.lies)) gore.forget(wolf);
		Body[e].dispose();
		wolf.dispose();
		forgets(e);
	}

	function forgets(e: number): void {
		removeEntity(game.ecs, e);
		for (const c of [Struck, Body, Side, In, Bulk, Carries]) delete c[e];
	}

	/** Lets go of some: those that live are gone, and the dead lie on where they are. */
	function drop(which: (s: Shown) => boolean): void {
		for (const s of shown.filter(which)) {
			if (!s.wolf.fallen) {
				remove(s);
				continue;
			}
			[s.wolf.told, s.wolf.severed] = [null, null];
			fell(s);
			left.push(s);
		}
		shown = shown.filter((s) => !which(s));
	}

	/** The dead lie on until the player is far from them and from all that came off them. */
	function lie(dt: number): void {
		const away = ({ wolf }: Shown) => Math.hypot(wolf.at.x - feet.x, wolf.at.z - feet.z) > LEFT && !game.lies.valley.gore.near(wolf, feet, LEFT);
		for (const s of left) if (away(s)) remove(s);
			else if (Math.hypot(s.wolf.at.x - feet.x, s.wolf.at.z - feet.z) < COMES) s.wolf.update(dt, []);
		left = left.filter((s) => Struck[s.e] === s.wolf);
	}

	function bitten(harm: number, way: Vector3): void {
		const met = ward(game, way, COSTS.bite);
		const much = met ? BLOCKED : 1;
		if (!life.hurt(pack.soften(harm * much))) return;
		if (!met) dents(game);
		game.jolt.set(0.07 * much, 0, (Math.random() < 0.5 ? -1 : 1) * 0.05 * much);
	}

	/** An ally's limb in its jaws. */
	function mauled(on: number, way: Vector3, by: number | null, harm: number): void {
		const minion = game.minions.find((m) => m.e === on);
		if (minion) return minion.hurt(harm, way);
		const ally = Enemy[on];
		if (!ally || ally.fallen) return;
		ally.hit(way, SHAKES, ally.middle, by);
		const limb = ally.limbs.find((l) => l.name === BITTEN[Math.floor(Math.random() * BITTEN.length)]) ?? ally.limbs.find((l) => l.name === 'chest');
		if (limb) ally.cut(limb, TEARS, way);
	}

	/** Whether those that are shown are the zone's. */
	let shared = false;

	/** One that is dead is not in anyone's way. */
	function fell({ e }: Shown): void {
		if (!Bulk[e]) return;
		removeComponent(game.ecs, e, Bulk);
		delete Bulk[e];
	}

	/** Those the zone moves, for all who share the valley. */
	function led(dt: number, { of, now }: NonNullable<Game['flock']>): void {
		const there = new Set(of.ids.map((id) => id - 1));
		drop((s) => !there.has(s.i));
		for (const i of there) {
			const at = of.at(i + 1, now);
			if (at?.kind !== 'timber-wolf' || denOf(i) < 0) continue;
			if (at.does !== 'die') risen.delete(i);
			if (risen.has(i)) continue;
			let s = shown.find((s) => s.i === i);
			// One that is up again has a body made anew.
			if (s?.wolf.fallen && at.does !== 'die') {
				drop((o) => o === s);
				s = undefined;
			}
			const lay = !s && at.does === 'die' ? [...left].reverse().find((s) => s.i === i && Math.hypot(s.wolf.at.x - at.x, s.wolf.at.z - at.z) < SAME) : undefined;
			if (lay) {
				left = left.filter((o) => o !== lay);
				shown.push((s = lay));
			}
			if (!s) {
				s = bear(i);
				s.wolf.no = i + 1;
				s.wolf.told = (harm, shakes) => of.strike(i + 1, harm, shakes);
				// What it lost before it was seen lies nowhere.
				s.wolf.without(game.host?.maimed.get(i + 1) ?? 0);
				Body[s.e].show(s.wolf.gone);
			}
			s.wolf.follow(dt, at);
			s.wolf.severed = null;
			maim(game, s.e, game.host?.maimed.get(i + 1) ?? 0);
			s.wolf.severed = (gone) => game.host?.severs(i + 1, gone);
			if (s.wolf.fallen) fell(s);
		}
		for (const { by, who, harm, way: { x, z } } of of.takes()) {
			const way = new Vector3(x, 0, z);
			if (who === null) bitten(harm, way);
			else mauled(who, way, shown.find((s) => s.i === by - 1)?.e ?? null, harm);
		}
	}

	/** Those of this page alone. */
	function alone(dt: number): void {
		for (const [d, { x, z, many }] of DENS.entries()) {
			const seat = keeps(d, game.hours);
			const pack = shown.filter((s) => s.den === d);
			for (const { wolf } of pack) wolf.keep(seat);
			const far = Math.min(...[{ x, z }, seat, ...pack.map((s) => s.wolf.at)].map((p) => Math.hypot(p.x - feet.x, p.z - feet.z)));
			if (far > GOES) {
				if (out.has(d)) leave(d);
				for (const [i, when] of slain) if (i >= firsts[d] && i < firsts[d] + many && clock - when > RETURNS) slain.delete(i);
			} else if (far < COMES && !out.has(d)) spawn(d);
		}
		if (!shown.length) return;
		const prey: Prey[] = [
			...(game.awake && life.dead === null ? [{ at: new Vector3(feet.x, feet.y, feet.z), who: null }] : []),
			...[...company(game).filter((e) => In[e] === 'valley' && !Enemy[e].fallen && !game.astride.has(e)), ...exposed(game)].map((e) => ({ at: Enemy[e].at, who: e, guards: Enemy[e].guards })),
			...game.minions.filter((m) => In[m.e] === 'valley').map(({ at, e, guards }) => ({ at, who: e, guards })),
		];
		for (const s of shown) {
			const { wolf, e, i } = s;
			const bite = wolf.update(dt * (game.numb.has(wolf) ? NUMB : 1), prey);
			if (bite?.who === null) bitten(bite.harm, bite.way);
			else if (bite) mauled(bite.who, bite.way, e, bite.harm);
			if (wolf.roused && wolf.hunting) for (const other of shown) if (other.wolf !== wolf && other.den === s.den && other.wolf.at.distanceTo(wolf.at) < HEARS) other.wolf.rouse(wolf.after);
			if (wolf.fallen && !slain.has(i)) {
				slain.set(i, clock);
				fell(s);
			}
		}
	}

	/** Shows those that are in view, or whose shadow may be. */
	function see(): void {
		view.setFromProjectionMatrix(seen.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
		for (const s of [...shown, ...left]) {
			const { wolf, e } = s;
			if (Bulk[e]) Bulk[e].yaw = wolf.yaw;
			sphere.center.copy(wolf.middle);
			const casts = Math.hypot(wolf.at.x - feet.x, wolf.at.z - feet.z) < ABOUT + 4;
			// One behind the player still throws its shadow ahead of them.
			wolf.figure.visible = casts || view.intersectsSphere(sphere);
			if (casts !== s.casts) {
				part(wolf.figure, 'body').layers[casts ? 'enable' : 'disable'](CASTS);
				s.casts = casts;
			}
		}
	}

	return (dt) => {
		if (!kind) {
			if (!loading) void load().catch((e) => console.warn('no wolves', e));
			loading = true;
			return;
		}
		clock += dt;
		// Those of the one kind are not those of the other.
		if (shared !== (game.flock !== null)) {
			shared = game.flock !== null;
			out.clear();
			// Those of the zone who died are not alive again for its being out of reach.
			if (!shared) for (const { i, wolf } of [...left, ...shown]) if (wolf.fallen) slain.set(i, clock);
			drop(() => true);
		}
		if (game.flock) led(dt, game.flock);
		else alone(dt);
		lie(dt);
		if (shown.length || left.length) see();
	};
}
