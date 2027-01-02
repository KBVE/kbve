import { AnimationMixer, Group, LoopOnce, Vector3, type AnimationAction, type AnimationClip, type Object3D, type ShaderMaterial, type SkinnedMesh, type Texture } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { FAST, Flight, HIGH, SHY, Way, type Bat } from '../bat';
import { CELL, type Spot } from '../dungeon';
import { file } from '../files';
import { bars, type Fixture } from '../fixture';
import { REACH, type Blade } from '../foe';
import { edge, type Game, type System } from '../game';
import { swept } from '../insect';
import { onward } from '../onward';
import { BOWL, DEEP, LINTEL } from '../props';
import { surface } from '../psx';
import type { Search } from '../search';
import { CASTS } from '../shadow';
import { sorted } from '../sorts';
import { View } from '../view';
import type { Warren } from '../warren';

/** How many keep together, how far one flies behind the next and how far out to either side, in metres. */
const COUNT = 3;
const LAGS = 0.9;
const SIDES = 0.4;
/** How far on along the way they are when they come, and off it they are taken away, in metres. */
const COMES = [7, 18] as const;
const GOES = 28;
/** With another player this near there are none, as each would see their own, in metres. */
const ALONE = 40;
/** How long after some are gone others come, and until a way is looked for again where there was none, in seconds. */
const AGAIN = [20, 50] as const;
const RETRY = 4;
/** The shortest way they go at a time, how finely it is gone over, and the least room there is to be under a ceiling they hang from, in metres. */
const LEAST = 1.6;
const EVERY = 0.4;
const ROOM = 2.7;
/** How steeply they go up and down by what is overhead, as a share of how far they go on, how much room they need about them, how far off it is looked for, and how high a road's arch is over its middle, in metres. */
const STEEP = 1.2;
const WINGS = 0.3;
const ABOUT = 3.5;
const ARCHES = 4;
/** How far over the height they fly at a gate's bars have to be, in metres. */
const OVER = 0.3;
/** Past this, in metres, the fog has them; and up to this they throw a shadow. */
const SEEN = 24;
const SHADES = 7;
/** How near a blade has to pass, in metres, how much blood a blow sheds, in cubic metres, and how long one lies there, in seconds. */
const STRUCK = 0.2;
const BLEEDS = 1.2e-4;
const LIES = 60;
const FALLS = 12;
/** How fast they go up and down at most, in metres a second. */
const RISES = 6;
/** How quickly they turn, roll and tip to how they are to be. */
const EASES = 8;
const FADES = 0.15;

const random = Math.random;
const between = ([least, most]: readonly [number, number]) => least + (most - least) * random();
type Clip = 'hang' | 'fly' | 'glide' | 'die';

/** Whether a gate so far `up` is in the way of bats. */
const low = (f: Fixture, up: number) => f.kind === 'gate' && bars(f, up).lo.y < HIGH + OVER;

/** How low what is overhead is about a place, seen from the floor of the level, in metres: they come down for a lintel, a raised gate, an arch, a bowl of fire or a passage before they are under it, and go up after. */
export function lid(warren: Pick<Warren, 'block' | 'fixtures' | 'lid' | 'near' | 'open'>, p: Spot): number {
	let least = Infinity;
	const under = (low: number, far: number) => (least = Math.min(least, low + Math.max(0, far) * STEEP));
	/** One across a way, along x or, if `turned`, along z. */
	const across = ({ x, z }: Spot, turned: boolean, half: number, low: number, deep: number) => {
		const [through, along] = turned ? [p.x - x, p.z - z] : [p.z - z, p.x - x];
		under(low - WINGS, Math.hypot(through, Math.max(0, Math.abs(along) - half)) - deep / 2 - WINGS);
	};
	const [cx, cz] = [Math.floor(p.x / CELL), Math.floor(p.z / CELL)];
	for (let x = cx - 2; x <= cx + 2; x++)
		for (let z = cz - 2; z <= cz + 2; z++) {
			if (!warren.open(x, z)) continue;
			under(warren.lid(x, z), Math.hypot(Math.max(0, x * CELL - p.x, p.x - (x + 1) * CELL), Math.max(0, z * CELL - p.z, p.z - (z + 1) * CELL)) - WINGS);
		}
	for (const f of warren.fixtures(p, ABOUT)) if (f.kind === 'gate') across(f, f.faces % 2 === 1, CELL / 2, f.h ?? LINTEL, DEEP);
	for (const { bx, bz } of warren.near(p, ABOUT)) {
		const { arches, props, torches } = warren.block(bx, bz);
		// The frame of a door is there also when its leaves are not.
		for (const d of props) if (d.kind === 'door') across(d, !!d.turned, CELL / 2, LINTEL, DEEP);
		for (const a of arches) across(a, a.turned, CELL, ARCHES, DEEP);
		for (const t of torches) if (t.hangs) under(t.y - BOWL.r - WINGS, Math.hypot(t.x - p.x, t.z - p.z) - BOWL.r - WINGS);
	}
	return least;
}

/** Whether they can all hang from the ceiling at a place, one in the middle and one to either side of the way as it goes there. */
export function perch(warren: Warren, p: Spot & { yaw: number }): boolean {
	if (warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL))) return false;
	const floor = height(warren, p);
	return [0, -SIDES, SIDES].every((aside) => {
		const at = beside(p, aside);
		const roof = warren.footing.roof!(at);
		return roof - floor > ROOM && lid(warren, at) >= roof - 0.01;
	});
}

/** The place so far to the side of another, seen the way it faces. */
const beside = ({ x, z, yaw }: Spot & { yaw: number }, aside: number): Spot => ({ x: x + Math.cos(yaw) * aside, z: z - Math.sin(yaw) * aside });

/** Whether something is shut at a place. */
const shut = (warren: Warren, p: Spot) => warren.props(p, CELL / 2).some((d) => d.kind === 'door' && !warren.swung(d)) || warren.fixtures(p, CELL / 2).some((f) => low(f, warren.moved(f)));

/** How far bats go along a way from `from`, about to `most`: to where they can hang before the first thing that is shut, or on to the next such place if there is none so near. Once on stairs they go all the way. */
export function stops(warren: Warren, way: Way, from: number, most: number): number {
	const climbs = (d: number) => {
		const p = way.at(d);
		return !!warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL));
	};
	for (let [d, last] = [from + EVERY, from]; ; d += EVERY) {
		const on = Math.min(d, way.long);
		if (shut(warren, way.at(on))) return last;
		if (climbs(on)) return way.long;
		if (on - from >= LEAST && perch(warren, way.at(on))) last = on;
		if (on >= most && last > from) return last;
		if (on >= way.long) return last;
	}
}

const spot = new Vector3();
/** Whether something shut is so near before a place along the way that whoever flies there has to wait. */
export function barred(warren: Pick<Warren, 'fixtures' | 'moved' | 'props' | 'swung'>, way: Way, d: number): boolean {
	const [a, b] = [way.at(d), way.at(d + 0.1)];
	const ahead = (p: Spot) => (p.x - a.x) * (b.x - a.x) + (p.z - a.z) * (b.z - a.z) > 0;
	return warren.props(a, CELL / 2).some((p) => p.kind === 'door' && !warren.swung(p) && ahead(p)) || warren.fixtures(a, CELL / 2).some((f) => low(f, warren.moved(f)) && ahead(f));
}

const height = ({ footing }: Pick<Warren, 'footing'>, { x, z }: Spot) => footing.ground(spot.set(x, 0, z), 0.01, 0);

/** One bat as it is drawn. */
class Winged {
	readonly root = new Group();
	readonly skins: SkinnedMesh[] = [];
	private readonly mixer: AnimationMixer;
	private readonly plays: Record<Clip, AnimationAction>;
	private was: Clip = 'hang';
	/** How fast it falls, once it is dead, in metres a second, and for how long it has been. */
	drop = 0;
	dead = 0;

	constructor(model: Object3D, clips: AnimationClip[], skin: ShaderMaterial, size: number) {
		this.root.add(clone(model));
		this.root.rotation.order = 'YXZ';
		this.root.scale.setScalar(size);
		this.root.traverse((o) => {
			const mesh = o as SkinnedMesh;
			if (!mesh.isSkinnedMesh) return;
			mesh.material = skin;
			mesh.frustumCulled = false;
			this.skins.push(mesh);
		});
		this.mixer = new AnimationMixer(this.root);
		this.plays = Object.fromEntries(clips.map((c) => [c.name, this.mixer.clipAction(c)])) as Record<Clip, AnimationAction>;
		this.plays.die.setLoop(LoopOnce, 1).clampWhenFinished = true;
		this.plays.hang.play().time = random();
	}

	play(clip: Clip, dt: number, rate = 1): void {
		if (clip !== this.was) {
			this.plays[clip].reset().play();
			this.plays[this.was].crossFadeTo(this.plays[clip], FADES, false);
			this.was = clip;
		}
		this.plays[clip].setEffectiveTimeScale(rate);
		this.mixer.update(dt);
	}

	set casts(is: boolean) {
		for (const s of this.skins) s.layers[is ? 'enable' : 'disable'](CASTS);
	}

	dispose(): void {
		this.root.removeFromParent();
		this.mixer.stopAllAction();
		for (const s of this.skins) s.skeleton.dispose();
	}
}

/** Dusk bats, each player's own: they hang on the way down from here, fly on along it from whoever comes near, and wait to be followed. */
export function bats(game: Game): System {
	const { feet, warren } = game;
	const { camera, renderer, world } = game.stage;
	const view = new View(camera);
	const at = new Vector3();
	let model: { scene: Object3D; clips: AnimationClip[]; skin: ShaderMaterial } | null = null;
	let loading = false;
	let search: Search<Spot[] | null> | null = null;
	/** Where the player was as it began. */
	const asked = new Vector3();
	let flight: Flight | null = null;
	const bodies = new Map<Bat, Winged>();
	let dead: Winged[] = [];
	let waits = 2;
	let before: Blade | null = null;

	async function load(): Promise<void> {
		const gltf = await new GLTFLoader().loadAsync(file('models/bat.glb'));
		sorted(gltf.scene, new Vector3());
		let map: Texture | null = null;
		gltf.scene.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && (map ??= ((o as SkinnedMesh).material as unknown as { map: Texture }).map));
		const made = { scene: gltf.scene, clips: gltf.animations, skin: surface({ map: map!, smooth: true }) };
		// Drawn once out of sight, or the first to come would stop the game to compile it.
		const early = new Winged(made.scene, made.clips, made.skin, 1).root;
		early.position.set(feet.x, -50, feet.z);
		world.add(early);
		await renderer.compileAsync(early, camera, world);
		early.removeFromParent();
		model = made;
	}

	function leave(): void {
		for (const b of bodies.values()) b.dispose();
		bodies.clear();
		flight = null;
		waits = between(AGAIN);
	}

	/** Has them hang somewhere on along the way, where the player does not see them come. */
	function hangs(way: Way): void {
		for (let d = COMES[0]; d <= Math.min(COMES[1], way.long - CELL * 2); d += 1) {
			const p = way.at(d);
			if (shut(warren, p) || !perch(warren, p)) continue;
			at.set(p.x, warren.footing.roof!(p) - 0.2, p.z);
			if (view.has(at, 1) && !warren.footing.struck(camera.position, at, true)) continue;
			const all = Array.from({ length: COUNT }, (_, i): Bat => ({ lag: i * LAGS, side: (i % 2 ? 1 : -1) * SIDES * Math.min(1, i), phase: random() * 9, d }));
			flight = new Flight(way, d, all, (from, most) => stops(warren, way, from, most), (d) => barred(warren, way, d));
			for (const b of all) {
				const body = new Winged(model!.scene, model!.clips, model!.skin, 0.9 + random() * 0.25);
				bodies.set(b, body);
				put(b, body, 0, true);
				world.add(body.root);
			}
			return;
		}
	}

	const gone = ({ x, z }: Spot) => Math.hypot(x - feet.x, z - feet.z) > GOES;
	const seen = ({ root }: Winged) => camera.position.distanceTo(root.position) < SEEN && view.has(root.position, 0.6) && !warren.footing.struck(camera.position, root.position, true);

	/** Puts one where it is by now. */
	function put(b: Bat, { root }: Winged, dt: number, first = false): void {
		if (!first && !dt) return;
		const on = flight!.way.at(b.d);
		const { x, z, yaw } = on;
		const flies = flight!.flies(b);
		const t = flight!.t + b.phase;
		const down = flight!.down(b);
		const aside = b.side + down * 0.12 * Math.sin(t * 5.3);
		const { x: px, z: pz } = beside(on, aside);
		const floor = height(warren, { x, z });
		const high = HIGH + 0.12 * Math.sin(t * 3.7);
		const roof = down < 1 ? warren.ceiling({ x: px, z: pz }) - 0.02 : Infinity;
		const y = floor + high + (down < 1 ? (roof - floor - high) * (1 - down) : 0);
		const was = root.position.y;
		// Floors and ceilings go up and down in steps, and they do not.
		const rise = Math.max(-RISES * dt, Math.min(RISES * dt, (y - was) * (1 - Math.exp(-dt * 9))));
		// Out of the way of what is overhead they are at once, however fast that is.
		const top = Math.min(roof, down < 1 || was + rise > floor + high + WINGS ? lid(warren, { x: px, z: pz }) - 0.02 : Infinity);
		root.position.set(px, Math.min(first ? y : was + rise, top), pz);
		const [tips, faces, rolls] = flies ? [Math.max(-0.7, Math.min(0.7, -Math.atan2(rise, FAST * dt))), yaw + 0.25 * Math.cos(t * 5.3), 0.2 * Math.sin(t * 5.3)] : [0, yaw + b.phase, 0];
		const soft = first ? 1 : 1 - Math.exp(-dt * EASES);
		const { x: tip, y: face, z: roll } = root.rotation;
		root.rotation.set(tip + (tips - tip) * soft, face + Math.atan2(Math.sin(faces - face), Math.cos(faces - face)) * soft, roll + (rolls - roll) * soft);
	}

	function struck(blade: Blade): void {
		for (const [b, body] of bodies) {
			at.copy(body.root.position);
			if (!flight!.flies(b)) at.y -= 0.1;
			if (!swept(camera.position, before!, blade, at, STRUCK, REACH) || warren.footing.struck(camera.position, at)) continue;
			game.spray.shed(at.clone(), at.clone().sub(camera.position).setY(0).normalize().setY(0.6), 0.7, BLEEDS);
			bodies.delete(b);
			flight!.bats.splice(flight!.bats.indexOf(b), 1);
			dead.push(body);
			// The rest do not wait for the next blow.
			flight!.startle();
		}
		if (!bodies.size) leave();
	}

	return (dt) => {
		if (!model) {
			if (!loading) void load().catch((e) => console.warn('no bats', e));
			loading = true;
			return;
		}
		view.look();
		waits -= dt;
		const alone = !game.others.some((o) => Math.hypot(o.x - feet.x, o.z - feet.z) < ALONE);
		// Asked about a place the player was taken away from, the level would be laid out there again.
		if (flight && [...bodies.values()].every(({ root }) => gone(root.position))) leave();
		if (!alone || gone(asked)) search = null;
		if (alone && !flight && !search && waits <= 0 && dt > 0) {
			asked.copy(feet);
			search = onward(warren, asked);
		}
		if (search) {
			const { done, value } = search.next();
			if (done) {
				[search, waits] = [null, RETRY];
				if (value && value.length > 3) hangs(new Way(value));
			}
		}

		const blade = game.hands.cutting ? edge(game) : null;
		if (blade && before && flight) struck(blade);
		before = blade;

		if (flight) {
			const p = flight.way.at(flight.held ? flight.bats[0].d : flight.from);
			const far = Math.hypot(p.x - feet.x, p.z - feet.z);
			if (flight.mode === 'hang' && far < SHY && !warren.footing.struck(camera.position, at.set(p.x, height(warren, p) + HIGH, p.z), true)) flight.startle();
			flight.update(dt);
			if ((flight.mode === 'gone' || !alone) && ![...bodies.values()].some(seen)) leave();
		}
		for (const [b, body] of bodies) {
			const flies = flight!.flies(b);
			put(b, body, dt);
			const away = camera.position.distanceTo(body.root.position);
			body.root.visible = away < SEEN && (away < SHADES || view.has(body.root.position, 0.6));
			body.casts = away < SHADES;
			// They beat their wings all the way up to the ceiling, and hold them still now and then on the way.
			if (body.root.visible) body.play(!flies ? 'hang' : flight!.down(b) > 0.99 && Math.sin((flight!.t + b.phase) * 2.6) > 0.75 ? 'glide' : 'fly', dt, flies ? 2.6 : 1);
		}
		dead = dead.filter((body) => {
			const { root } = body;
			if (gone(root.position)) {
				body.dispose();
				return false;
			}
			body.dead += dt;
			body.play('die', dt, 1.6);
			const floor = height(warren, root.position) + 0.03;
			if (root.position.y > floor) {
				body.drop += FALLS * dt;
				root.position.y = Math.max(floor, root.position.y - body.drop * dt);
				const left = Math.exp(-dt * EASES);
				root.rotation.set(root.rotation.x * left, root.rotation.y, root.rotation.z * left);
			}
			root.visible = view.has(root.position, 0.6);
			if (body.dead < LIES || root.visible) return true;
			body.dispose();
			return false;
		});
	};
}
