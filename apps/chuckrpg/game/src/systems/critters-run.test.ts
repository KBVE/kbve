import { createWorld } from 'bitecs';
import { BufferGeometry, Material, Object3D, PerspectiveCamera, Scene, Skeleton, SkinnedMesh, Texture, Vector3, type Group } from 'three';
import { beforeEach, expect, it, vi } from 'vitest';
import { Boons } from '../boons';
import { CELL, SPAN, type Spot } from '../dungeon';
import { Struck, type Game, type System } from '../game';
import type { Blade } from '../foe';
import { LINTEL, type Prop } from '../props';
import { Life } from '../health';
import { faces } from '../masonry.fixture';
import { rig } from '../rig.fixture';
import { spelldb } from '../rows';
import { Spider } from '../spider';
import { Shelter } from '../spells/holy-shield';
import { APART } from '../stairs';
import { Warren } from '../warren';
import { bats } from './bats';
import { hung, opens } from './doors.fixture';
import { spiders } from './spiders';

const models = { bat: await rig('bat'), spider: await rig('spider') };
vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		loadAsync(path: string) {
			const model = models[/spider/.test(path) ? 'spider' : 'bat'];
			const scene = model.body();
			const mesh = new SkinnedMesh(new BufferGeometry(), Object.assign(new Material(), { map: new Texture() }));
			mesh.bind(new Skeleton([]));
			scene.add(mesh);
			return Promise.resolve({ scene, animations: model.clips });
		}
	},
}));
vi.mock('../sorts', async (real) => ({ ...(await real<typeof import('../sorts')>()), sorted: () => {} }));
vi.mock('../psx', async (real) => ({ ...(await real<typeof import('../psx')>()), surface: () => new Material() }));
vi.mock('../cuts', async (real) => ({ ...(await real<typeof import('../cuts')>()), anatomy: () => ({}) }));
vi.mock('../shadow', async (real) => ({ ...(await real<typeof import('../shadow')>()), ghost: () => new Object3D() }));
vi.mock('../sever', async (real) => ({ ...(await real<typeof import('../sever')>()), Remains: class { dispose() {} } }));
vi.mock('./guard', () => ({ ward: () => null }));
vi.mock('./wear', () => ({ dents: () => {} }));
vi.mock('../roster', async (real) => ({ ...(await real<typeof import('../roster')>()), held: ({ slot }: Game) => slot === 0 }));

const blade = vi.hoisted(() => ({ now: null as Blade | null }));
vi.mock('../game', async (real) => ({ ...(await real<typeof import('../game')>()), edge: () => blade.now }));

beforeEach(() => void (Struck.length = 0));

async function goes(system: (game: Game) => System, seed = 3, level = 0) {
	const warren = new Warren(seed);
	const from = { x: warren.start.x + level * APART * SPAN, z: warren.start.z };
	while (warren.scout(from));
	// What is open there is not the same on each level.
	const clear = ({ x, z }: Spot) => warren.open(Math.floor(x / CELL), Math.floor(z / CELL)) && !warren.stair(Math.floor(x / CELL), Math.floor(z / CELL));
	warren.start = [...Array(144).keys()].map((i) => ({ x: from.x + (i % 12) * CELL, z: from.z - Math.floor(i / 12) * CELL })).find(clear)!;
	const world = new Scene();
	const game = {
		ecs: createWorld(), feet: new Vector3(warren.start.x, 0, warren.start.z), warren, ground: warren.footing, life: new Life(), boons: new Boons(), pack: { news: [], soften: (n: number) => n }, numb: new Map(), others: [], awake: true, host: null, jolt: new Vector3(), lies: {}, hands: { cutting: null }, kinds: { bandit: { inside: new Material() } },
		stage: { camera: new PerspectiveCamera(60, 1.5, 0.1, 40), world, renderer: { compileAsync: () => Promise.resolve() } },
	} as unknown as Game;
	const run = system(game);
	run(0, 0);
	await new Promise((r) => setTimeout(r, 20));
	const tick = (seconds: number, does: () => boolean | void = () => {}) => {
		for (let t = 0; t < seconds; t += 1 / 30) {
			game.stage.camera.position.set(game.feet.x, game.feet.y + 1.6, game.feet.z);
			game.stage.camera.updateMatrixWorld();
			run(1 / 30, t);
			if (does()) return true;
		}
		return false;
	};
	return { game, warren, world, tick, run };
}

const led: number[] = [];
it.each([3, 7, 21, 99].flatMap((seed) => [0, 1, 2].map((level) => [seed, level])))('bats lead whoever follows them to the stairs down, in dungeon %i on level %i', async (seed, level) => {
	const { game, warren, world, tick, run } = await goes(bats, seed, level);
	const { feet } = game;
	const all = () => world.children.filter((o) => (o as Group).isGroup);
	// Close by the stairs there may be nowhere for them to hang.
	if (!tick(30, () => all().length === 3)) return;
	led.push(seed);
	const was = new Map(all().map((o) => [o, o.position.clone()]));
	let [most, turned, still, down] = [0, 0, 0, false];
	const faced = new Map(all().map((o) => [o, o.rotation.clone()]));
	const { camera } = game.stage;
	const legs = new Set<string>();
	tick(240, () => {
		const flock = all();
		if (!flock.length) return true;
		const there = () => flock.map((o) => [...o.position.toArray(), o.rotation.x, o.rotation.y, o.rotation.z]);
		const stood = there();
		run(0, 0);
		if (all().length) expect(there(), 'they stand still while the game does').toEqual(stood);
		still = flock[0].position.distanceTo(was.get(flock[0])!) < 0.06 && down ? still + 1 : 0;
		// At the end they wait to be out of sight.
		if (still > 90) {
			Object.assign(feet, { x: flock[0].position.x + 3 });
			camera.lookAt(camera.position.x + 9, camera.position.y, camera.position.z);
			return;
		}
		for (const o of flock) {
			const [a, b] = [o.rotation, faced.get(o)!];
			for (const d of [a.x - b.x, a.y - b.y, a.z - b.z]) turned = Math.max(turned, Math.abs(d));
			b.copy(a);
			const p = o.position;
			expect(Number.isFinite(p.x + p.y + p.z)).toBe(true);
			expect(warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL))).toBe(true);
			expect(p.y, 'none is in the ceiling').toBeLessThan(warren.footing.roof!(p));
			most = Math.max(most, was.get(o)!.distanceTo(p));
			// Doors open round them as they come, so their leaves do not count.
			const met = was.get(o)!.distanceTo(p) > 1e-6 ? warren.footing.struck(was.get(o)!, p) : null;
			if (met && !(met.of?.kind === 'door' && met.at.y < LINTEL)) expect.fail(`one goes into ${met.of?.kind ?? (met.iron ? 'bars' : 'stone')} at ${met.at.toArray().map((v) => v.toFixed(2))}`);
			was.get(o)!.copy(p);
			down ||= !!warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL))?.down;
		}
		const p = flock[0].position;
		legs.add(`${Math.round(p.x)},${Math.round(p.z)}`);
		// Whoever follows opens doors as they come to them, and is right under the bats at once.
		opens(warren, p, 4);
		Object.assign(feet, { x: p.x, y: warren.footing.ground(new Vector3(p.x, 0, p.z), 0.01, 0), z: p.z });
	});
	expect(down).toBe(true);
	expect(legs.size).toBeGreaterThan(5);
	// None jumps from one place to another.
	expect(most * 30).toBeLessThan(12);
	expect(turned, 'nor from one way to another').toBeLessThan(0.8);
	expect(all().length).toBe(0);
});
it('and in most of those there were some to follow', () => expect(led.length).toBeGreaterThanOrEqual(9));

it.each([3, 7, 21])('bats wait before a door that is shut while they are in the air, and go on once it is open, in dungeon %i', async (seed) => {
	const { game, warren, world, tick } = await goes(bats, seed);
	const all = () => world.children.filter((o) => (o as Group).isGroup);
	expect(tick(30, () => all().length === 3)).toBe(true);
	let door: Prop | undefined;
	let was = all()[0].position.clone();
	tick(240, () => {
		const p = all()[0].position;
		const [dx, dz] = [p.x - was.x, p.z - was.z];
		was = p.clone();
		const straight = Math.hypot(dx, dz) > 0.13 && Math.min(Math.abs(dx), Math.abs(dz)) < 0.01;
		const ahead = [1, 2, 3].map((n) => ({ x: (Math.floor(p.x / CELL) + n * Math.round(dx * 7) + 0.5) * CELL, z: (Math.floor(p.z / CELL) + n * Math.round(dz * 7) + 0.5) * CELL }));
		if (straight && ahead.every((c) => warren.open(Math.floor(c.x / CELL), Math.floor(c.z / CELL)) && !warren.stair(Math.floor(c.x / CELL), Math.floor(c.z / CELL)))) return !!(door = hung(warren, ahead[1], Math.abs(dx) > Math.abs(dz)));
		opens(warren, p, 4);
		Object.assign(game.feet, { x: p.x, y: warren.footing.ground(new Vector3(p.x, 0, p.z), 0.01, 0), z: p.z });
	});
	expect(door).toBeTruthy();
	const side = (o: Object3D) => Math.sign(door!.turned ? o.position.x - door!.x : o.position.z - door!.z);
	const before = all().map(side);
	tick(8);
	expect(all().map(side)).toEqual(before);
	const held = all()[0].position.clone();
	warren.push(door!, held);
	tick(3);
	expect(all()[0].position.distanceTo(held)).toBeGreaterThan(2);
});

it.each([['bats in the air', bats], ['dead bats', bats], ['spiders', spiders]] as const)('%s have nothing laid out again where the player was taken away from', async (what, system) => {
	const { game, warren, world, tick } = await goes(system);
	const { feet } = game;
	const all = () => world.children.filter((o) => (o as Group).isGroup);
	if (system === spiders) for (let i = 0; i < 80 && !Struck.length; i++) {
		const at = { x: warren.start.x + Math.cos(i) * 20, z: warren.start.z + Math.sin(i) * 20 };
		if (!warren.open(Math.floor(at.x / CELL), Math.floor(at.z / CELL))) continue;
		Object.assign(feet, at);
		while (warren.scout(feet));
		tick(10);
	}
	else {
		expect(tick(30, () => all().length === 3)).toBe(true);
		const { x, y, z } = all()[0].position;
		Object.assign(feet, { x, z });
		if (what === 'dead bats') {
			Object.assign(game, { hands: { cutting: 1 }, spray: { shed: () => {} } });
			const { struck } = warren.footing;
			warren.footing.struck = () => null;
			for (let i = 0; i < 90 && all().length; i++) {
				const p = all()[i % 3].position;
				Object.assign(feet, { x: p.x, z: p.z + 0.8 });
				blade.now = { base: new Vector3(p.x, y - 0.7, p.z + 0.4), tip: new Vector3(p.x, p.y - 0.1, p.z) };
				tick(0.01);
			}
			Object.assign(game, { hands: { cutting: null } });
			warren.footing.struck = struck;
		} else tick(0.5);
	}
	const there = () => (system === spiders ? Object.values(Struck) : all());
	const were = there();
	expect(were.length).toBeGreaterThan(0);
	Object.assign(feet, { x: warren.start.x + APART * SPAN, z: warren.start.z });
	while (warren.scout(feet));
	warren.forget(feet);
	const had = warren.held;
	tick(3);
	expect([there().filter((o) => were.includes(o as never)), warren.held]).toEqual([[], had]);
});

it('bats are not there while another player is near, and those that are leave once they are not seen', async () => {
	const { game, warren, world, tick } = await goes(bats);
	const all = () => world.children.filter((o) => (o as Group).isGroup);
	const other = { id: 2, x: warren.start.x + 3, y: 0, z: warren.start.z, name: 'other', dead: false };
	game.others = [other];
	expect(tick(60, () => all().length > 0)).toBe(false);
	game.others = [];
	expect(tick(30, () => all().length === 3)).toBe(true);
	game.others = [other];
	const { camera } = game.stage;
	const [struck, had] = [warren.footing.struck, all()[0].position.clone()];
	const look = camera.updateMatrixWorld.bind(camera);
	camera.updateMatrixWorld = () => (camera.lookAt(had), look());
	warren.footing.struck = () => null;
	expect(tick(2, () => all().length < 3)).toBe(false);
	warren.footing.struck = struck;
	camera.updateMatrixWorld = () => (camera.lookAt(camera.position.clone().multiplyScalar(2).sub(had)), look());
	expect(tick(1, () => !all().length)).toBe(true);
});

it('bats and spiders hang right under the ceiling as it is drawn', async () => {
	let [flocks, threads] = [0, 0];
	for (const seed of [3, 7, 21, 99]) {
		const { warren, world, tick } = await goes(bats, seed);
		const { over } = faces(warren);
		const all = () => world.children.filter((o) => (o as Group).isGroup);
		if (!tick(30, () => all().length === 3)) continue;
		flocks++;
		for (const { position: p } of all()) expect(over(p)[0] - p.y, `a bat in dungeon ${seed}`).toBeCloseTo(0.02, 3);
	}
	for (const seed of [3, 7, 21, 99]) {
		Struck.length = 0;
		const { game, warren, tick } = await goes(spiders, seed);
		const { over } = faces(warren);
		game.awake = false;
		for (let i = 0; i < 24; i++) {
			const at = { x: warren.start.x + Math.cos(i) * 24, z: warren.start.z + Math.sin(i) * 24 };
			if (!warren.open(Math.floor(at.x / CELL), Math.floor(at.z / CELL))) continue;
			Object.assign(game.feet, at);
			while (warren.scout(game.feet));
			tick(4);
			for (const s of Struck.filter((s): s is Spider => s instanceof Spider && s.roof !== null)) {
				threads++;
				expect(s.roof! - over(s.at)[0], `a spider in dungeon ${seed}`).toBeLessThan(0.02);
			}
		}
	}
	expect(flocks).toBeGreaterThan(1);
	expect(threads).toBeGreaterThan(5);
});

it('another spider comes only a good while after one is killed', async () => {
	const { game, warren, tick } = await goes(spiders);
	const far = [...Array(80).keys()].map((i) => ({ x: warren.start.x + Math.cos(i) * 20, z: warren.start.z + Math.sin(i) * 20 })).find((p) => warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL)) && !warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL)))!;
	Object.assign(game.feet, far);
	while (warren.scout(game.feet));
	game.awake = false;
	const live = () => Struck.filter((s): s is Spider => s instanceof Spider && !s.fallen);
	expect(tick(60, () => live().length === 2)).toBe(true);
	tick(10);
	const [s] = live();
	for (let i = 0; i < 50 && !s.fallen; i++) s.cut(s.limbs[0], 10);
	expect(live().length).toBe(1);
	expect(tick(40, () => live().length > 1)).toBe(false);
	expect(tick(120, () => live().length > 1)).toBe(true);
});

it.each([['', false], [', but not through a holy shield', true]] as const)('spiders come, bite with venom%s, and are gone where the zone has the say', async (_, sheltered) => {
	const { game, warren, tick } = await goes(spiders);
	const { feet, life } = game;
	const there = () => Struck.filter((s): s is Spider => s instanceof Spider);
	tick(20);
	expect(there().every((s) => Math.hypot(s.at.x - warren.start.x, s.at.z - warren.start.z) > 9)).toBe(true);
	const far = [...Array(80).keys()].map((i) => ({ x: warren.start.x + Math.cos(i) * 20, z: warren.start.z + Math.sin(i) * 20 })).find((p) => warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL)) && !warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL)))!;
	Object.assign(feet, far);
	while (warren.scout(feet));
	expect(tick(60, () => there().length === 2)).toBe(true);
	const [s] = there();
	if (sheltered) life.wards.set('holy-shield', new Shelter(spelldb['holy-shield'].power, 60));
	const bitten = tick(20, () => {
		// Beside it, where no wall is.
		const p = [...Array(16).keys()].map((i) => new Vector3(s.at.x + 0.7 * Math.cos(i * 0.4), 0, s.at.z + 0.7 * Math.sin(i * 0.4))).find((p) => {
			const to = p.clone().setY(warren.footing.ground(p, 0.01, 0) + 0.9);
			const free = to.clone();
			warren.footing.collide(free, 0.2, to.y - 0.9);
			return warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL)) && free.distanceTo(to) < 1e-6 && !warren.footing.struck(s.middle, to, true);
		});
		if (p) Object.assign(feet, { x: p.x, y: warren.footing.ground(p, 0.01, 0), z: p.z });
		return life.taken > 0;
	});
	expect([bitten, game.boons.ails.has('venom')]).toEqual([true, !sheltered]);
	expect(life.now).toBeGreaterThan(0);
	game.host = {} as never;
	tick(0.1);
	expect(there()).toEqual([]);
});

it('spiders do not come to an account’s character while it waits for the zone, and stand still while the game does', async () => {
	const { game, warren, tick, run } = await goes(spiders);
	const there = () => Struck.filter((s): s is Spider => s instanceof Spider);
	const far = [...Array(80).keys()].map((i) => ({ x: warren.start.x + Math.cos(i) * 20, z: warren.start.z + Math.sin(i) * 20 })).find((p) => warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL)) && !warren.stair(Math.floor(p.x / CELL), Math.floor(p.z / CELL)))!;
	Object.assign(game.feet, far);
	while (warren.scout(game.feet));
	Object.assign(game, { slot: 0, apart: true });
	expect(tick(60, () => there().length > 0)).toBe(false);
	game.apart = false;
	expect(tick(60, () => there().length === 2)).toBe(true);
	const [s] = there();
	const was = s.at.clone();
	Object.assign(game.feet, { x: was.x, y: was.y, z: was.z });
	for (let i = 0; i < 90; i++) run(0, 0);
	expect([s.at.distanceTo(was), there().length, game.life.taken]).toEqual([0, 2, 0]);
	game.apart = true;
	run(0, 0);
	expect(there()).toEqual([]);
});

it('a bat is cut down by a blade that gets to it, and not through a wall', async () => {
	const { game, warren, world, tick } = await goes(bats);
	const all = () => world.children.filter((o) => (o as Group).isGroup);
	expect(tick(30, () => all().length === 3)).toBe(true);
	const { x, y, z } = all()[0].position;
	const shed = vi.fn();
	Object.assign(game, { hands: { cutting: 1 }, spray: { shed } });
	Object.assign(game.feet, { x, y: y - 2.8, z: z + 0.8 });
	const swing = () => {
		for (const dx of [-0.3, 0, 0.3]) {
			blade.now = { base: new Vector3(x + dx, y - 0.7, z + 0.4), tip: new Vector3(x + dx, y - 0.1, z) };
			tick(0.01);
		}
	};
	warren.footing.struck = () => new Vector3() as never;
	swing();
	expect(shed).not.toHaveBeenCalled();
	warren.footing.struck = () => null;
	swing();
	expect(shed).toHaveBeenCalled();
});
