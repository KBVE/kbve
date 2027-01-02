import { DataTexture, Fog, LinearFilter, MathUtils, Mesh, PerspectiveCamera, RedFormat, Scene, Vector3, type ShaderMaterial, type SkinnedMesh } from 'three';
import { Arch, exits, within, without } from '../arch';
import type { Glow } from '../brands';
import { DAY } from '../clock';
import { barred, parted, shutOut } from '../closing';
import { HANGS, jambs, OPEN as SIZE } from '../doorway';
import { CLEAR, Clouds, OPEN, STILL, Sun, burns, dawn, earth, heaven, heavens } from '../day';
import { SPAN, type Spot } from '../dungeon';
import { Spray, Stains } from '../blood';
import { Brush } from '../brush';
import type { Bed } from '../flowers';
import { Boulders, stone } from '../boulders';
import { Forest } from '../forest';
import { GIRTH, type Foe } from '../foe';
import { Bulk, Enemy, In, Side, bodies, bulks, type Game, type System } from '../game';
import { entered, enters } from '../entered';
import { crowd } from './crowd';
import { Gore } from '../gore';
import { dusk } from '../glass';
import type { Again, Made } from '../land.worker';
import { heading } from '../heading';
import { Drops } from '../loot';
import { relays, strewn } from '../lying';
import { about } from '../lamps';
import { struck as lands, timber } from '../outdoors';
import { Place } from '../place';
import { SPELL, TORCH as FLAME, scene as shared } from '../psx';
import { Land, stays } from '../resting';
import { saves } from '../roster';
import type { Stood } from '../save';
import { casts } from '../shadow';
import { FOV } from '../stage';
import { floorOf } from '../stairs';
import { Soil } from '../soil';
import { ALTAR, BARROWS, buried, CROWNS, centre, footing, GATES, height, recentred, replant, settled, shut, land, PIECE, PIECES, sunlit, waits, type Piece, type Boulder, type Tree } from '../valley';
import { beside, flank, RADIUS, stood, under } from '../walker';
import { wayside } from '../wayside';
import { allied, clears, company, giveWay, send as put } from './foes';
import { taken } from './shrine';
import { CRUMB, STOREY, trail } from './trail';
import type { View } from '../tour';
import { words } from '../words';

/** How far anything is seen there, in metres. */
const FAR = 3000;
/** How far off corners are no longer darkened. */
const CORNERS = [18, 45];
/** How near a doorway the other side of it is drawn, from within and from without, in metres. */
const SEEN = { within: 16, without: 26 };
/** How much brighter than the sky's light on the land what falls in by one is, and what is seen of the dark from far off. */
const FALLS = 6;
const DARK = [0.02, 0.02, 0.015] as const;
/** How much of that a shut door lets by. */
const SHUT = 0.06;
/** How near its place someone who comes along stands still, and how fast they go at most, in metres and metres a second. */
const THERE = 0.7;
/** How near one stays where they are while the player only turns about, in metres: within reach of being spoken to. */
const STAYS = 2.1;
/** How much further off one who stands there already may be, in metres, or they would set off and stop by turns. */
const LEEWAY = 0.15;
/** How little one has moved who is held up, in metres; for how long before they are put by the player unseen, and seen, in seconds; and how far from the player that is, in metres. */
const STIRS = 0.4;
const WAITS = [4, 9];
const ROOMY = 1.2;
/** How far before a barrow a new game begins, in metres: far enough that the party's horses are in view beside it. */
const BEFORE = 22;
/** How far before one an altar puts who leaves by it, in metres. */
const PUTS = 5;
const FAST = 4;
/** How fast they come to a player who is in a fight, in metres a second, and from how far: the fray knows no way for them from further. */
const HASTE = 5;
const HELPS = 12;
/** How near they are then let go, in metres: a way from further off may lead out of what the fray knows. */
const JOINS = 5;
/** How far from where they began one has walked off, in metres. */
const OFF = 1;
/** How near the altar someone can pray at it, in metres. */
const PRAYS = 1.9;
/** How far a fire out here lights, in metres, and how brightly. One that is carried is seen by further than one by the road. */
const LIT = { reach: 9.5, bright: 1.05 };
/** The colour of a fire's light out here: redder than below, or the night's grade, which takes most colour out, would leave it white. */
const EMBER = new Vector3(2.2, 1, 0.25);
const HELD = { reach: 15, bright: 1.2 };
/** How much more there is to see by between the walls of a room lit by candles, beside the night's light. */
const BOUNCES = 0.35;
/** How far from a doorway one that is thrown through it comes out, in metres. */
const TORCHES = 0.5;
/** Where the title looks at the valley from, how high over the ground, and what at. */
/** How many pieces of the land the graphics card is given a frame. */
const UPLOADS = 2;

/** Whether the player is at the valley's altar and looks at it. */
export function kneeling({ feet, me, outside }: Game): boolean {
	const [x, z] = [ALTAR.x - feet.x, ALTAR.z - feet.z];
	const far = Math.hypot(x, z);
	return outside && far < PRAYS && -x * Math.sin(me.yaw) - z * Math.cos(me.yaw) > far * 0.75;
}

/** Has a save and the zone go by where the player was until the floors there are known, or no more. */
export function awaits(game: Game, due: Game['due']): void {
	game.due = due;
	waits(due);
}

/** What is found of where those who are awaited begin. */
const finds = new WeakMap<object, { at: Spot & { y: number }; way: ReturnType<typeof enters> }>();

/** Has one who began before the floors there were known go up once they are, unless they have walked off. */
export function arrives(game: Game): void {
	const { due, feet } = game;
	if (!due) return;
	let find = finds.get(due);
	const off = !find && Math.hypot(feet.x - due.x, feet.z - due.z) > OFF;
	if (!off && !settled(due)) return;
	if (!off) {
		if (!find) {
			// Online the zone may have them on the floor already.
			const low = buried(feet);
			const { x, z } = low ? due : feet;
			const y = low || !buried({ x, y: due.y ?? -Infinity, z }) ? due.y : feet.y;
			finds.set(due, (find = { at: { x, y: feet.y, z }, way: enters({ x, z }, y) }));
		}
		const { done, value } = find.way.next();
		// What they are under would push them about meanwhile.
		Object.assign(feet, done ? value : find.at);
		if (!done) return;
	}
	awaits(game, null);
}

/**
 * The surface, floor 0: a valley under the sky, and the doorways between it and the dungeon. `begin` starts the player
 * there. `pass` goes before all else, and takes them through. `within` runs while they are in the dungeon, `without` while they are out of it, when `lights` has the dungeon's lamps.
 */
export function surface(game: Game, lights: System): { whole: () => boolean; begin: (was?: Stood) => void; pass: (dt: number) => void; within: System; without: System; /** Draws the sun's shadows: nothing in the valley may move after it. */ shades: () => void; place: Place; vista: (now: number, view: View, lean?: { x: number; y: number }) => void; scene: Scene; rock: ShaderMaterial; forest: Forest; bed: () => Bed | null; bare: (picked: ReadonlyMap<string, unknown>) => void } {
	const { feet, me, pack, realm, stage, warren } = game;
	const { camera, world } = stage;
	const scene = new Land();
	const place = new Place(scene, stage.renderer, FAR);
	// Only how far off corners are darkened comes from this.
	scene.fog = new Fog(0, ...CORNERS);
	const sun = new Sun(stage.renderer);
	const over = new DataTexture(new Uint8Array(CROWNS.n ** 2), CROWNS.n, CROWNS.n, RedFormat);
	over.magFilter = over.minFilter = LinearFilter;
	over.needsUpdate = true;
	const ground = earth(game.walls, sun, over);
	const forest = new Forest(sun);
	scene.add(stays(forest));
	const fallen = new Boulders(ground);
	scene.add(stays(fallen));
	const brush = new Brush(sun, over);
	scene.add(stays(brush));
	const clouds = new Clouds(stage.renderer);
	scene.add(heaven(clouds));
	place.use();
	shared.uFogRange.value.set(...CLEAR);
	for (let i = 0; i <= SPELL; i++) shared.uLampColors.value[i].setScalar(0);
	// Under the sky one sees by that, and nothing brightens for being come near to.
	shared.uGleam.value.setScalar(0);
	const hearth = shared.uHearthLight.value;
	const [fog, ambient, grade, tone, lamps, colors] = [shared.uFog.value, shared.uAmbient.value, shared.uGrade.value, shared.uTone.value, shared.uLamps.value, shared.uLampColors.value];
	stage.home.use();

	/** What has come and is yet to be put in the scene, and what is there. */
	const fresh: Piece[] = [];
	const soil = new Soil(PIECES, PIECE, ground);
	scene.add(...soil.meshes);
	/** Whether some of the ground kept aside has yet to be handed over. */
	let spared = false;
	function lay(piece: Piece): void {
		brush.lies(piece);
		fresh.push(piece);
	}
	/** Hands the graphics card a few pieces, or it would be given all of them in the frame they are first seen in. */
	function upload(): void {
		stage.renderer.setRenderTarget(stage.view);
		for (const piece of fresh.splice(0, UPLOADS)) soil.lay(piece);
		soil.upload(stage.renderer);
		spared = false;
		stage.renderer.setRenderTarget(null);
	}
	// One now, so that the ground is compiled with the rest.
	lay(land().next().value!);
	upload();
	footing.ground(feet, 0, 0);
	const works = new Worker(new URL('../land.worker.ts', import.meta.url), { type: 'module' });
	let first = true;
	/** Whether all of it is there. Until then there is only haze outside, and no way out. */
	let came = false;
	const whole = () => came && !fresh.length;
	/** The ground being laid about a new centre, kept aside until all of it is there. */
	let moving: { to: Again; lie: Float32Array; trees?: Tree[]; logs?: Tree[]; crowns?: Uint8Array; boulders?: Boulder[] } | null = null;
	let working = true;
	function take(made: Made): void {
		if (moving) {
			if (!made) settle(moving);
			else if ('piece' in made) {
				brush.lies(made.piece, moving.to, moving.lie);
				soil.spare(made.piece);
				spared = true;
			} else if ('trees' in made) Object.assign(moving, { trees: made.trees, logs: made.logs, crowns: made.crowns });
			else if ('boulders' in made) moving.boulders = made.boulders;
			return;
		}
		if (!made) {
			came = true;
			brush.grow(stage.renderer);
			forest.rooted(brush.lie);
		}
		else if ('piece' in made) {
			if (!first) lay(made.piece);
			first = false;
		} else if ('trees' in made) {
			forest.plant([...made.trees, ...made.logs]);
			over.image.data!.set(made.crowns);
			over.needsUpdate = true;
		} else if ('boulders' in made) fallen.lie(made.boulders);
		else {
			forest.grown(made.kind, made.detail, made.shape);
			if (made.detail === 0) timber(made.kind, made.shape);
		}
	}
	works.onmessage = ({ data }: MessageEvent<Made>) => take(data);
	/** Puts the ground about a new centre in place of what was, all in one frame. */
	function settle({ to, lie, trees, logs = [], crowns, boulders }: NonNullable<typeof moving>): void {
		soil.turn();
		[centre.x, centre.z] = [to.x, to.z];
		heavens.uNear.value.set(to.x, to.z);
		if (boulders) fallen.lie(boulders);
		if (trees && crowns) {
			forest.plant([...trees, ...logs]);
			replant(trees);
			over.image.data!.set(crowns);
			over.needsUpdate = true;
		}
		(brush.lie.image.data as Float32Array).set(lie);
		brush.grow(stage.renderer);
		moving = null;
	}
	/** Has the ground laid about the player again once they are far enough from where it is finest. */
	function follow(): void {
		if (!working || moving || !whole()) return;
		const to = recentred(feet.x, feet.z);
		if (!to) return;
		moving = { to, lie: new Float32Array((brush.lie.image.data as Float32Array).length) };
		works.postMessage(to);
	}
	// Where no worker may run it is done here, late but whole.
	works.onerror = () => {
		working = false;
		if (first) void import('../land.worker').then(({ works }) => [...works()].forEach(([made]) => take(made)));
	};

	const ways = exits(warren.seed).map(({ at, yaw }, i) => {
		const b = BARROWS[i];
		const inner = new Arch(at, yaw, DARK, new Vector3(), 1);
		const foot = new Vector3(b.x, height(b.x + b.dx, b.z + b.dz), b.z);
		const outer = new Arch(foot, Math.atan2(b.dx, b.dz), DARK, new Vector3(), 0);
		const set = (geometry: ReturnType<typeof within>, on: Vector3, turn: number) => {
			const mesh = casts(new Mesh(geometry, game.stuff));
			mesh.position.copy(on);
			mesh.rotation.y = turn;
			return mesh;
		};
		for (const { x, z, w, d } of jambs(at, yaw)) {
			const [dx, dz] = Math.abs(Math.sin(yaw)) > 0.5 ? [d / 2, w / 2] : [w / 2, d / 2];
			warren.frames.push({ lo: new Vector3(x - dx, at.y, z - dz), hi: new Vector3(x + dx, at.y + 2.6, z + dz) });
		}
		world.add(inner.mesh, set(within(), at, yaw));
		scene.add(outer.mesh, set(without(), foot, Math.atan2(b.dx, b.dz)));
		const gate = { ...GATES[i], y: foot.y };
		scene.add(casts(game.chambers.hang(gate, SIZE.w, SIZE.h)));
		return { inner, outer, gate };
	});
	if (ways.length && game.resumes?.north === undefined) game.north = ways[0].outer.mesh.rotation.y - ways[0].inner.mesh.rotation.y - Math.PI;
	shut.gate = (g) => !warren.swung(g);
	const behind = trail(game, ways, send);
	game.after = (at) => behind.after(at, 2, CRUMB);

	scene.add(wayside(game.stuff));

	/** How much of the sun or the moon comes over the hills to whoever is seen there, eased. */
	let shone = 1;
	/** Has the sky, and all that is under it, be as they are at this hour. */
	function turn(): void {
		const { haze, key, night, sky, sun, sunAt } = dawn(game.hours);
		fog.setRGB(...haze);
		ambient.setRGB(...sky).multiplyScalar(1 + BOUNCES * game.homely * night);
		const seen = night * (1 - game.homely);
		const [r, g, b] = OPEN.day.map((v, i) => v + (OPEN.night[i] - v) * seen);
		grade.setRGB(r, g, b);
		tone.set(OPEN.full + (OPEN.pale - OPEN.full) * seen, OPEN.deep);
		// So far off that it lights all alike.
		lamps[0].set(key.x * 4e3, key.y * 4e3, key.z * 4e3, 1e6);
		colors[0].set(...sun).multiplyScalar(shone);
		for (const { inner } of ways) {
			inner.air.set(...haze);
			// To eyes used to firelight the night gives next to nothing.
			inner.glow.tint!.set(...sky).multiplyScalar(FALLS * (1 - 0.85 * night));
		}
		dark = night;
		dusk(game.hours, night);
		burning = 1 - 0.78 * MathUtils.smoothstep(sunAt.y, -0.12, 0.25);
	}
	/** How much the fires by the road give beside the day's light. */
	let burning = 1;
	/** How much of the night there is, 0 to 1. */
	let dark = 0;
	// A flame wavers slowly and a little: more, or faster, and the ground it lights pulses.
	const flicker = (at: Spot, now: number) => 0.95 + 0.03 * Math.sin(now * 2.3 + at.x * 2.1) + 0.02 * Math.sin(now * 4.1 + at.z * 1.7);
	/** Has the fires by the road burn, and gives those carried nearest to a place the lamps after the sun's. */
	function kindle(at: Spot, now: number): void {
		const far = (f: Spot) => Math.hypot(f.x - at.x, f.z - at.z);
		const tint = FLAME.clone().lerp(EMBER, dark * (1 - 0.55 * game.homely));
		burns.copy(tint).multiplyScalar(LIT.bright * burning * flicker({ x: 0, z: 0 }, now));
		hearth.copy(burns);
		shared.uHearthCount.value = about(at, shared.uHearths.value, LIT.reach);
		const carried: Glow[] = [...game.fires, ...yard.brands.all.map((b) => b.glow)].filter((f, i, all) => f.lit > 0 && all.indexOf(f) === i);
		carried.sort((a, b) => far(a.at) - far(b.at));
		for (let i = STILL; i <= SPELL; i++) {
			const fire = carried[i - STILL];
			const small = fire?.small ?? 1;
			if (fire) lamps[i].set(fire.at.x, fire.at.y, fire.at.z, HELD.reach * Math.sqrt(small));
			colors[i].copy(fire?.tint ?? tint).multiplyScalar(fire ? fire.lit * small * HELD.bright * burning * flicker(fire.at, now) : 0);
		}
	}

	// Once with a body in it, or the first step outside would wait for that to be compiled.
	scene.add(...game.self);
	turn();
	sun.goes(game.hours);
	clouds.draw();
	sun.draw(scene, camera.position);
	world.add(...game.self);

	/** What lies about and what it lies on, in the dungeon and out here. */
	const { arrows, brands, dropped, drops, ground: floor } = game;
	const { gore, spray, stains, struck } = game;
	game.lies.dungeon = { arrows, brands, dropped, drops, ground: floor, gore, spray, stains, struck };
	const pools = new Stains(null, undefined, false, true);
	const flies = new Spray(lands, pools);
	const yard = (game.lies.valley = { arrows: arrows.elsewhere(footing), dropped: [], brands: brands.elsewhere(scene, footing), drops: new Drops(footing, drops.clock), ground: footing, gore: new Gore(scene, flies, footing), spray: flies, stains: pools, struck: lands });
	pools.show(stage.renderer, feet);
	scene.add(yard.arrows.mesh, pools.mesh, flies.mesh);
	const lain = relays(yard, (at) => under(footing, at), settled, game.resumes?.outside?.drops);
	game.lies.valley.lain = lain.waits;
	game.lies.valley.relays = lain.adds;
	game.keeps.push(({ outside }) => void outside?.drops.push(...strewn(yard, true).map((one) => ({ ...one, from: undefined })), ...lain.left()));

	let out = false;
	/** Where in the dungeon the player left it. */
	let inside: Spot = { x: 0, z: 0 };
	/** The way they last went in by. */
	let entry = ways[0];

	/** Puts one who comes along at a spot of the place the player is in. */
	function send(e: number, { x, z }: Spot): void {
		const [from, to] = out ? [world, scene] : [scene, world];
		const foe = Enemy[e];
		put(game, e, from, to, out ? 'valley' : 'dungeon');
		foe.at.set(x, feet.y, z);
		foe.level.collide(foe.at, GIRTH, feet.y);
		foe.at.y = foe.level.ground(foe.at, GIRTH, feet.y);
		foe.raise(null);
		foe.walk(null, 0);
	}

	/** Puts the player on the other side of a doorway, on the floor under `y` there if that is known. */
	function step(way: (typeof ways)[number], at: Spot, y?: number): void {
		const [from, to] = out ? [way.outer, way.inner] : [way.inner, way.outer];
		out = !out;
		if (out) inside = way.inner.front(0.6);
		game.outside = out;
		Object.assign(game, game.lies[out ? 'valley' : 'dungeon']);
		(out ? scene : world).add(...game.self);
		stage.show(out ? place : stage.home, (p) => from.map(p, to).at);
		feet.level = out ? footing : floor;
		[feet.x, feet.z] = [at.x, at.z];
		feet.y = stood(feet.level, feet, y);
		game.hands.move = null;
		game.blocking = game.hands.holding = false;
		game.led = game.legs.kick = game.rolls = null;
		awaits(game, null);
		game.altar.talk = game.speaks.talk = game.desk.talk = null;
		game.sink = game.legs.twist = 0;
		behind.through(way);
		pack.news.push(out ? words('floors.valley') : words(floorOf(Math.floor(feet.x / SPAN)).name));
	}

	/** Has the player's company stand beside them, but for the fallen. */
	const gathers = (): void => company(game).filter((e) => !Enemy[e].fallen).forEach((e, n) => send(e, by(beside(footing, feet, me.yaw, n % 2 > 0))));

	/** Takes who has paid an altar for it out before the barrow they came in by. */
	function rises(): void {
		const at = entry.outer.front(PUTS);
		footing.collide(at, RADIUS, footing.ground(at, 0, 0));
		me.yaw = heading(at.yaw);
		step(entry, at);
		Object.assign(feet, { rise: 0, grounded: true });
		game.slip.set(0, 0, 0);
		game.north = 0;
		gathers();
		pack.news.push(saves(game));
	}

	function pass(dt: number): void {
		game.hours += (dt * 24) / DAY;
		turn();
		// Who is held by the wall behind an opening does not move, but still means to go in.
		const by = game.strides.clone().multiplyScalar(dt);
		// Who comes out by another door than they went in by finds the sun where it is.
		if (out) game.north *= Math.exp(-dt * 4);
		if (!dt || game.life.dead !== null || !whole() || realm.in) return;
		if (taken(game)) return rises();
		for (const { inner, outer, gate } of ways) {
			const [from, to] = out ? [outer, inner] : [inner, outer];
			if (from.takes(feet, by)) {
				const { at, turn } = from.exit(new Vector3(feet.x, camera.position.y, feet.z), to);
				const eyes = from.map(new Vector3(feet.x, feet.y, feet.z).add(game.slip), to).at;
				me.yaw += turn;
				game.north = MathUtils.euclideanModulo(game.north - turn + Math.PI, Math.PI * 2) - Math.PI;
				if (out) entry = { inner, outer, gate };
				step({ inner, outer, gate }, at);
				game.slip.copy(eyes).sub(new Vector3(feet.x, feet.y, feet.z));
				return;
			}
		}
	}

	game.doorway = (place, a, b) => {
		if (!whole()) return null;
		for (const { inner, outer } of ways) {
			const [from, to] = place === 'valley' ? [outer, inner] : [inner, outer];
			const at = from.crosses(a, b);
			if (!at) continue;
			const { turn } = from.map(at, to);
			return { at, to: place === 'valley' ? 'dungeon' : 'valley', there: (p) => from.map(p, to).at, back: (p) => to.map(p, from).at, turns: (way) => way.clone().applyAxisAngle(camera.up, turn) };
		}
		return null;
	};

	/** Sends the torches that were thrown into a doorway on through it, and has those beyond it fly and fall. */
	function sail(dt: number): void {
		if (!dt) return;
		game.lies[out ? 'dungeon' : 'valley'].brands.update(dt);
		for (const place of ['dungeon', 'valley'] as const) {
			const { brands } = game.lies[place];
			for (const b of brands.all.filter((b) => b.body && !b.rests)) {
				const [head, foot] = b.body!.points;
				const door = game.doorway(place, b.last, head.at);
				if (!door) continue;
				const { mesh } = b.item;
				const far = game.lies[door.to].brands;
				// Wholly beyond it, or the wall there would have its foot.
				const at = door.there(door.at).add(door.turns(head.at.clone().sub(b.last)).setY(0).setLength(TORCHES));
				const beyond = far.toss(at, door.turns(head.at.clone().sub(foot.at)), door.turns(head.at.clone().sub(b.last).divideScalar(dt)), b.by);
				if (b.of) beyond.of = b.of;
				mesh.visible = false;
				brands.remove(b);
			}
		}
	}

	/** Has the player begin outside: where they were, or looking at the barrow that the first road leads from. */
	function begin(was?: Stood): void {
		const [door] = ways;
		if (!door) return;
		const at = was ?? door.outer.front(BEFORE);
		me.yaw = heading(was ? was.yaw : at.yaw + Math.PI);
		step(door, at, was?.y);
		if (was && !settled(was)) awaits(game, { x: was.x, y: Number.isFinite(was.y) ? was.y : undefined, z: was.z });
		else if (was) Object.assign(feet, entered(was, was.y));
		game.north = 0;
		// They began below.
		gathers();
	}

	/** Has what is beyond the nearest doorway drawn, if any is near, and returns that one. */
	function peer(): (typeof ways)[number] | null {
		// Daylight comes in as the door lets it.
		for (const { inner, gate } of ways) inner.glow.lit = SHUT + (1 - SHUT) * game.chambers.ajar(gate);
		const range = out ? SEEN.without : SEEN.within;
		const own = ({ inner, outer }: (typeof ways)[number]) => (out ? outer : inner);
		const [near] = stage.through || !whole() ? [] : ways.filter((w) => own(w).faces(camera.position, range) && (!out || game.chambers.ajar(w.gate) > 0 || w.outer.far(feet) < HANGS)).sort((a, b) => own(a).far(feet) - own(b).far(feet));
		for (const w of ways) own(w).shows = w === near;
		if (!near) return null;
		const [from, to] = out ? [near.outer, near.inner] : [near.inner, near.outer];
		stage.through = { from, to, place: out ? stage.home : place };
		return near;
	}

	/** A place beside the player for one who comes along, or before them where a shut door is between. */
	function by<T extends Spot>(to: T): T | Spot {
		if (!parted(feet, to, game.hours)) return to;
		const ahead = beside(footing, feet, me.yaw + Math.PI, false);
		return parted(feet, ahead, game.hours) ? { x: feet.x, z: feet.z } : ahead;
	}
	const bars: Foe['bars'] = (from, to) => barred(from, to, GIRTH, game.hours, game.ajar);
	/** Where each who comes along last got anywhere, and how long ago, in seconds. */
	const held = new WeakMap<Foe, { at: Vector3; long: number }>();
	/** Has one who cannot get to the player be where the player last was: soon if nobody sees it, later if they do. Into a house that is shut they only walk, by a leaf that stands open. */
	function lost(foe: Foe, dt: number): boolean {
		if (shutOut(foe.at, feet, game.hours)) return held.delete(foe), false;
		const was = held.get(foe);
		if (!was || was.at.distanceTo(foe.at) > STIRS) {
			held.set(foe, { at: foe.at.clone(), long: 0 });
			return false;
		}
		was.long += dt;
		const seen = (p: Vector3) => p.clone().sub(camera.position).normalize().dot(camera.getWorldDirection(new Vector3())) > 0.4;
		if (was.long < WAITS[0]) return false;
		const last = by<Spot & { y?: number }>(behind.lately(ROOMY) ?? beside(footing, feet, me.yaw, false));
		const to = new Vector3(last.x, ('y' in last ? last.y : undefined) ?? feet.y, last.z);
		if (was.long < WAITS[1] && (seen(foe.at) || seen(to))) return false;
		foe.at.copy(to);
		footing.collide(foe.at, GIRTH, foe.at.y);
		foe.at.y = footing.ground(foe.at, GIRTH, foe.at.y);
		foe.walk(null, 0);
		held.delete(foe);
		return true;
	}

	/** Further than this above or below the player one may still be on a stair, in metres. */
	const STEPS = 0.4;
	const flanks = flank(footing);
	/** Those who stand near the player. */
	const idles = new WeakSet<Foe>();
	/** Those who are on their way to a player in a fight. */
	let helped = new WeakSet<Foe>();
	function walk(e: number, n: number, dt: number, most = FAST): void {
		const foe: Foe = Enemy[e];
		const stand = () => {
			held.delete(foe);
			foe.walk(null, 0);
		};
		// Who is shut out waits there until the player is out again.
		if (shutOut(foe.at, feet, game.hours, game.ajar)) return stand();
		const clears = behind.out(foe.at);
		const waits = behind.waits(n % 2 > 0);
		// On another floor, the only way known is the one the player took.
		const aloft = Math.abs(foe.at.y - feet.y) > STOREY && Math.max(foe.at.y - height(foe.at.x, foe.at.z), feet.y - height(feet.x, feet.z)) > STOREY;
		if (!aloft && !clears && !waits && game.strides.lengthSq() < 0.01 && Math.hypot(foe.at.x - feet.x, foe.at.z - feet.z) < STAYS + (idles.has(foe) ? LEEWAY : 0)) return idles.add(foe), stand();
		idles.delete(foe);
		const to = clears ?? waits ?? by(flanks(feet, me.yaw, n % 2 > 0, performance.now() / 1000));
		behind.opens(e, to, dt);
		const straight = (p: Spot) => new Vector3(p.x - foe.at.x, 0, p.z - foe.at.z);
		const far = straight(to).length();
		if (!aloft && far <= (clears ? 0.1 : THERE)) return stand();
		if (lost(foe, dt)) return;
		// Round what is in between; too far off for a way to be known, by where the player went.
		const track = () => {
			const by = behind.after(foe.at, Math.abs(foe.at.y - feet.y) > STEPS ? 1 : 2, CRUMB);
			return by && straight(by).lengthSq() > 0.01 ? straight(by).normalize() : null;
		};
		const route = () => game.route?.(foe, dt, foe.at, new Vector3(to.x, foe.at.y, to.z)) ?? null;
		const way = clears ? null : aloft ? (track() ?? route()) : (route() ?? track());
		foe.walk(way ?? straight(to).normalize(), Math.min(most, 1 + far));
	}

	const eye = new PerspectiveCamera(FOV, 1, 0.05, FAR);
	/** Draws the valley as the title shows it, with nobody about, turned a little by `lean`, -1 to 1 each way. All of the land must be there. */
	function vista(now: number, { to, up, x, z }: View, lean = { x: 0, y: 0 }): void {
		eye.position.set(x, height(x, z) + up, z);
		eye.lookAt(to.x, height(to.x, to.z) + to.up, to.z);
		eye.rotateY(-lean.x * 0.07);
		eye.rotateX(-lean.y * 0.04);
		const was = shone;
		shone = sunlit(x, eye.position.y, z, heavens.uKey.value);
		turn();
		shone = was;
		clouds.draw();
		kindle(to, now);
		// What is beyond a doorway is drawn only for the player.
		for (const { outer } of ways) outer.shows = false;
		const hidden = [...game.self, ...bodies(game).map((e) => Enemy[e].figure)].filter((o) => o.visible);
		for (const o of hidden) o.visible = false;
		eye.aspect = camera.aspect;
		eye.updateProjectionMatrix();
		fallen.look(eye.position, eye);
		forest.look(eye.position, sun.goes(game.hours));
		sun.draw(scene, eye.position);
		stage.survey(place, eye);
		for (const o of hidden) o.visible = true;
	}

	return {
		scene,
		/** The mountains' stone, for what is of it and stands alone. */
		rock: stone(ground, true),
		forest,
		/** Where the flowers drawn are, once that is known. */
		bed: () => brush.bed,
		/** Has the plants on these spots be bare of what was picked. */
		bare: (picked: ReadonlyMap<string, unknown>) => brush.flora.bare(picked),
		begin,
		vista,
		/** Whether all of the land is there to be seen. */
		whole,
		pass,
		place,
		within: (dt, now) => {
			behind.run(dt);
			sail(dt);
			if (fresh.length || spared) upload();
			// Before they are seen through a doorway.
			if (ways.some(({ inner }) => inner.far(feet) < SEEN.within * 2)) clouds.draw();
			else clouds.lost();
			const near = peer();
			for (const { inner } of ways) if (inner.far(feet) < SEEN.within) game.fires.push(inner.glow);
			if (near) {
				const { x, y, z } = near.outer.mesh.position;
				shone = sunlit(x, y + 1, z, heavens.uKey.value);
				const carried = game.fires;
				game.fires = [];
				kindle({ x, z }, now);
				game.fires = carried;
				fallen.look(near.outer.mesh.position);
				forest.look(near.outer.mesh.position, sun.goes(game.hours));
				sun.draw(scene, near.outer.mesh.position);
			}
		},
		without: (dt, now) => {
			clears(game);
			lain.run();
			arrives(game);
			if (fresh.length || spared) upload();
			follow();
			if (game.kneels) pack.news.push(saves(game));
			game.kneels = false;
			// In a fight the fray has them, but for those too far off to be in it; otherwise they come along.
			const afoot = allied(game).filter((e) => !Enemy[e].fallen && !game.astride.has(e));
			const { fray } = game;
			const helps = (e: number) => {
				const far = Math.hypot(Enemy[e].at.x - feet.x, Enemy[e].at.z - feet.z);
				const led = (fray!.mind(e)?.on ?? null) === null && !fray!.leaves.has(e) && far > (helped.has(Enemy[e]) ? JOINS : HELPS);
				if (led) helped.add(Enemy[e]);
				else helped.delete(Enemy[e]);
				return led;
			};
			if (fray?.calm ?? true) {
				helped = new WeakSet();
				afoot.forEach((e, n) => walk(e, n, dt));
			} else afoot.forEach((e, n) => helps(e) && walk(e, n, dt, HASTE));
			crowd(bulks(game).filter((e) => !(Enemy[e] && Bulk[e].under)).map((e) => Bulk[e]));
			giveWay(afoot.map((e) => Enemy[e].at), feet, dt);
			for (const e of bodies(game)) {
				Enemy[e].bars = Side[e] === 'ally' ? bars : null;
				if (!game.host?.moves(e)) Enemy[e].update(dt, Enemy[e].whom([camera.position, ...game.eyes]));
				Enemy[e].figure.visible = true;
			}
			behind.run(dt);
			yard.brands.update(dt);
			yard.gore.update(dt, feet);
			pools.show(stage.renderer, feet);
			sail(dt);
			stage.through = null;
			const near = peer();
			if (near) {
				// The dungeon's lamps and walls go by where the player's feet are.
				const [{ x, z }, { fires }] = [feet, game];
				const by = near.inner.front(0.05);
				[feet.x, feet.z] = [by.x, by.z];
				game.fires = [near.inner.glow, ...game.lies.dungeon.brands.all.map((b) => b.glow)];
				stage.home.use();
				// What is about the last doorway is built already; what is about another comes a few rows a frame.
				game.chambers.update(inside, 1, by);
				lights(dt, now);
				stage.home.lit = game.lit;
				place.use();
				game.fires = fires;
				[feet.x, feet.z] = [x, z];
			}
			game.lit = [];
			clouds.draw();
			shone += (sunlit(feet.x, feet.y + 1, feet.z, heavens.uKey.value) - shone) * (1 - Math.exp(-dt * 3));
			kindle(feet, now);
			forest.look(camera.position, sun.goes(game.hours));
		},
		shades: () => {
			fallen.look(camera.position, camera);
			sun.draw(scene, camera.position, true, true);
		},
	};
}
