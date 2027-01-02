import { BufferGeometry, Group, Material, Object3D, PerspectiveCamera, Scene, Skeleton, SkinnedMesh, Texture, Vector2, Vector3 } from 'three';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { heavens } from '../day';
import { dice } from '../dungeon';
import { KINDS, fowl, live, round } from '../fowl';
import type { Game } from '../game';
import PLANS from '../houses.json';
import { Land } from '../resting';
import { rig } from '../rig.fixture';
import { HAMLET, TARN, floor, flooded, footing, height, road, tarn } from '../valley';
import { View } from '../view';
import { free } from './birds';
import { butterflies } from './butterflies';
import { fowls, land, place, roofs, soars } from './fowls';
import { housed } from './insects';

const all = ['sparrow', 'duck', 'seagull', 'stork', 'swallow', 'eagle', 'butterfly1', 'butterfly2', 'butterfly3', 'butterfly4', 'butterfly5'];
const models = Object.fromEntries(await Promise.all(all.map(async (n) => [n, await rig(n)] as const)));
vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		loadAsync(path: string) {
			const name = /models\/(\w+)/.exec(path)![1];
			const scene = models[name].body();
			scene.name = name;
			const mesh = new SkinnedMesh(new BufferGeometry(), Object.assign(new Material(), { map: new Texture() }));
			mesh.bind(new Skeleton([]));
			scene.add(mesh);
			return Promise.resolve({ scene, animations: models[name].clips });
		}
	},
}));
vi.mock('../sorts', async (real) => ({ ...(await real<typeof import('../sorts')>()), sorted: () => {} }));
vi.mock('../psx', async (real) => ({ ...(await real<typeof import('../psx')>()), surface: () => new Material() }));

beforeEach(() => void (heavens.uNight.value = 0));

function game(x: number, z: number) {
	const camera = new PerspectiveCamera(60, 1.5, 0.1, 400);
	return { feet: { x, y: height(x, z), z }, awake: true, stage: { camera }, wind: { way: new Vector2(1, 0), strength: 1 } } as unknown as Game;
}
const named = (scene: Scene, of: RegExp) => scene.children.filter((o): o is Group => of.test(o.children[0]?.name ?? ''));
async function runs(run: (dt: number, now: number) => void, g: Game, seconds: number, each: (now: number) => void = () => {}, from = 0) {
	for (let i = 0; i < seconds * 30; i++) {
		g.stage.camera.position.set(g.feet.x, g.feet.y + 1.6, g.feet.z);
		g.stage.camera.updateMatrixWorld();
		run(1 / 30, from + i / 30);
		each(i / 30);
		if (i < 40) await Promise.resolve();
	}
}

describe('where the birds are', () => {
	it('sparrows find room by the houses all along the village', () => {
		const d = dice(4);
		let found = 0;
		for (let z = 50; z < 130; z += 8) {
			const p = place('sparrow', { x: road(z), z }, [5, 22], () => d(4096) / 4096);
			if (!p) continue;
			found++;
			expect([housed(p.x, p.z), flooded(p.x, p.z)]).toEqual([false, 0]);
		}
		expect(found).toBeGreaterThan(7);
	});

	it('from nearly everywhere on the tarn there is somewhere to flee to', () => {
		const d = dice(6);
		const roll = () => d(4096) / 4096;
		for (const name of ['duck', 'seagull', 'stork'] as const) {
			let [tried, flees] = [0, 0];
			for (let i = 0; i < 200; i++) {
				const p = place(name, TARN, [0, 26], roll);
				if (!p) continue;
				tried++;
				const from = { ...p, y: height(p.x, p.z) + flooded(p.x, p.z) };
				// It asks anew each frame, so a few of them may find nothing.
				if ([...Array(8)].some(() => land(name).goal(from, { x: p.x + 2, z: p.z, speed: 5 }))) flees++;
			}
			expect(flees / tried, name).toBeGreaterThan(0.95);
		}
	});

	it('sparrows fly round the houses, however their way bends', () => {
		const d = dice(8);
		const roll = () => d(4096) / 4096;
		const l = land('sparrow');
		let [flown, bent] = [0, 0];
		const into = new Set<number>();
		for (let i = 0; i < 400; i++) {
			const z = 50 + roll() * 80;
			const p = place('sparrow', { x: road(z), z }, [5, 22], roll);
			if (!p) continue;
			const b = fowl(KINDS.sparrow, p, l, roll);
			live(b, 0, l, roll, { x: p.x + 1, z: p.z, speed: 1 });
			if (b.trip) flown++;
			if (b.trip?.wide) bent++;
			for (let n = 0; n < 60 * 20 && b.mode === 'fly'; n++) {
				live(b, 1 / 60, l, roll);
				if (b.y < height(b.x, b.z) + 5 && !free(b.x, b.z)) into.add(i);
			}
		}
		expect(bent).toBeGreaterThan(150);
		// A corner may be grazed between two looks.
		expect(into.size / flown).toBeLessThan(0.05);
	});

	it('swallows keep over every roof, and the eagle over the ground, all the way round', () => {
		const d = dice(9);
		const roll = () => d(4096) / 4096;
		for (let n = 0; n < 30; n++) {
			const r = roofs(roll);
			for (let t = 0; t < 40; t += 0.1) {
				const p = round(r, t);
				HAMLET.forEach(({ house, block: b }, i) => {
					if (Math.hypot(b.x - p.x, b.z - p.z) < Math.hypot(b.w, b.d) / 2) expect(p.y).toBeGreaterThan(floor(i) + PLANS[house].high);
				});
				expect(p.y).toBeGreaterThan(height(p.x, p.z) + 3);
			}
		}
		for (const [x, z] of [[road(80), 80], [60, -100], [-66, -600], [-90, 20]]) {
			const r = soars(x, z, roll);
			for (let t = 0; t < 60; t += 0.2) {
				const p = round(r, t);
				expect(p.y - height(p.x, p.z)).toBeGreaterThan(12);
			}
		}
	});
});

it('the tarn has its ducks, seagulls and storks, which stay where they can be and flee who runs at them', async () => {
	const g = game(TARN.x + 30, TARN.z);
	const scene = new Scene();
	const run = fowls(g, scene);
	const count = KINDS.duck.count + KINDS.seagull.count + KINDS.stork.count;
	const birds = () => named(scene, /duck|seagull|stork/);
	let afloat = 0;
	await runs(run, g, 60, (now) => {
		if (now < 20) return;
		for (const o of birds()) {
			const { x, y, z } = o.position;
			expect(Number.isFinite(x + y + z)).toBe(true);
			expect(y).toBeGreaterThan(height(x, z) - 0.3);
			if (o.children[0].name === 'duck' && flooded(x, z) > 0.2 && Math.abs(y - tarn()) < 0.2) afloat++;
		}
	});
	expect(birds().length).toBe(count);
	expect(afloat).toBeGreaterThan(100);
	const [duck] = named(scene, /duck/);
	const was = duck.position.clone();
	Object.assign(g.feet, { x: was.x + 2, z: was.z });
	await runs(run, g, 4);
	expect(duck.position.distanceTo(was)).toBeGreaterThan(5);
	// Nor are they left behind.
	Object.assign(g.feet, { x: road(80), z: 80 });
	await runs(run, g, 0.1);
	expect(birds().length).toBe(0);
});

it('none of the tarn come in plain view of who looks over it', async () => {
	const g = game(TARN.x + 65, TARN.z);
	const { camera } = g.stage;
	const scene = new Scene();
	const run = fowls(g, scene);
	const birds = () => named(scene, /duck|seagull|stork/);
	const known = new Set<Group>();
	const near = () => {
		for (const o of birds()) {
			if (!known.has(o)) expect(o.position.distanceTo(camera.position)).toBeGreaterThan(84);
			known.add(o);
		}
	};
	camera.position.set(g.feet.x, g.feet.y + 1.6, g.feet.z);
	camera.lookAt(TARN.x, tarn(), TARN.z);
	await runs(run, g, 20, near);
	camera.lookAt(g.feet.x + 9, g.feet.y, g.feet.z);
	await runs(run, g, 20);
	expect(birds().length).toBe(KINDS.duck.count + KINDS.seagull.count + KINDS.stork.count);
});

/** Goes from one place to another in so many seconds with an eye on one of them all the while, and counts those that come or go in plain view. */
async function leaves(system: typeof fowls | typeof butterflies, of: RegExp, drawn: number, [from, to]: { x: number; z: number }[], seconds: number, dusk = false) {
	const g = game(from.x, from.z);
	const { camera } = g.stage;
	const scene = new Scene();
	const run = system(g, scene);
	const them = () => named(scene, of);
	const view = new View(camera);
	const plain = (o: Group) => view.has(o.position, 0) && o.position.distanceTo(camera.position) < drawn - 1;
	// All round, for them to come.
	for (let i = 0; i < 16; i++) {
		camera.rotation.set(0, (i * Math.PI) / 4, 0);
		await runs(run, g, 3);
	}
	const most = them().length;
	const seen = { came: 0, went: 0, most, met: 0 };
	let was = them();
	expect(most).toBeGreaterThan(0);
	for (let i = 0; i < seconds * 30; i++) {
		const t = i / (seconds * 30);
		const [x, z] = [from.x + (to.x - from.x) * t, from.z + (to.z - from.z) * t];
		Object.assign(g.feet, { x, y: height(x, z), z });
		if (dusk && t > 0.3) heavens.uNight.value = 1;
		camera.position.set(x, g.feet.y + 1.6, z);
		if (was[0]) camera.lookAt(was[0].position);
		camera.updateMatrixWorld();
		run(1 / 30, i / 30);
		view.look();
		const are = them();
		seen.met += are.filter(plain).length;
		seen.went += was.filter((o) => !are.includes(o) && plain(o)).length;
		seen.came += are.filter((o) => !was.includes(o) && plain(o)).length;
		seen.most = Math.max(seen.most, are.length);
		was = are;
	}
	return seen;
}
const { sparrow, duck, seagull, stork } = KINDS;
const water = duck.count + seagull.count + stork.count;
it.each([
	['sparrows', fowls, /sparrow/, 85, sparrow.count, [{ x: road(110), z: 110 }, { x: road(200), z: 220 }], 40],
	["the tarn's birds", fowls, /duck|seagull|stork/, 85, water, [{ x: TARN.x, z: TARN.z + 60 }, { x: TARN.x, z: TARN.z + 135 }], 30],
	['swallows', fowls, /swallow/, 90, 5, [{ x: road(120), z: 120 }, { x: road(260), z: 275 }], 40],
	['the eagle', fowls, /eagle/, 170, 1, [{ x: road(120), z: 120 }, { x: road(-160), z: -160 }], 40],
	['butterflies', butterflies, /butterfly/, 20, 7, [{ x: road(20), z: 20 }, { x: road(-20), z: -20 }], 40],
] as const)('%s neither come nor go in plain view, by day or as night falls, and are no more for it', async (_, system, of, drawn, count, way, seconds) => {
	for (const dusk of [false, true]) {
		heavens.uNight.value = 0;
		const seen = await leaves(system, of, drawn, dusk ? [way[0], way[0]] : [...way], seconds, dusk);
		expect(seen.met).toBeGreaterThan(0);
		expect({ dusk, came: seen.came, went: seen.went, over: Math.max(0, seen.most - count) }).toEqual({ dusk, came: 0, went: 0, over: 0 });
	}
});

it.each([['sparrows', fowls, /sparrow/, 85], ['butterflies', butterflies, /butterfly/, 20]] as const)('%s come in plain view until the game is first entered, and not behind a pause', async (_, system, of, drawn) => {
	for (const entered of [false, true]) {
		let came = 0;
		// Where each comes is chance, so there are several flocks, and a wide view.
		for (let n = 0; n < 6; n++) {
			const g = game(road(100), 100);
			const { camera } = g.stage;
			camera.fov = 120;
			camera.updateProjectionMatrix();
			const scene = new Scene();
			const run = system(g, scene);
			const view = new View(camera);
			const known = new Set<Group>();
			g.awake = entered;
			await runs(run, g, 0.03);
			g.awake = false;
			await runs(run, g, 6, () => {
				view.look();
				for (const o of named(scene, of)) {
					if (!known.has(o) && view.has(o.position, 0) && o.position.distanceTo(camera.position) < drawn - 1) came++;
					known.add(o);
				}
			});
		}
		expect([entered, came > 0]).toEqual([entered, !entered]);
	}
});

it('all of them keep still while the game does, whatever they are at', async () => {
	for (const [x, z, system, of] of [[TARN.x + 30, TARN.z, fowls, /duck|seagull|stork/], [road(85), 85, fowls, /sparrow|swallow|eagle/], [road(20), 20, butterflies, /butterfly/]] as const) {
		const g = game(x, z);
		const scene = new Scene();
		const run = system(g, scene);
		let now = 0;
		await runs(run, g, 20);
		for (let n = 0; n < 40; n++) {
			await runs(run, g, 0.2);
			const all = named(scene, of);
			const was = all.map((o) => [...o.position.toArray(), o.rotation.x, o.rotation.y, o.rotation.z]);
			expect(was.length).toBeGreaterThan(3);
			run(0, (now += 3.3));
			all.forEach((o, k) => [...o.position.toArray(), o.rotation.x, o.rotation.y, o.rotation.z].forEach((v, j) => expect(Math.abs(v - was[k][j]), `${o.children[0].name} ${'xyz'[j % 3]}`).toBeLessThan(1e-6)));
		}
	}
});

it('the village has its sparrows and swallows by day, and an eagle over it, and none by night', async () => {
	const g = game(road(85), 85);
	const scene = new Scene();
	const run = fowls(g, scene);
	await runs(run, g, 40);
	expect([/sparrow/, /swallow/, /eagle/].map((n) => named(scene, n).length)).toEqual([KINDS.sparrow.count, 5, 1]);
	// One in the air may be over a roof.
	for (const { position: p } of named(scene, /sparrow/)) if (p.y < height(p.x, p.z) + 0.3) expect(housed(p.x, p.z)).toBe(false);
	heavens.uNight.value = 1;
	const { camera } = g.stage;
	for (let i = 0; i < 8; i++) {
		camera.rotation.y = (i * Math.PI) / 4;
		await runs(run, g, 8);
	}
	expect(named(scene, /sparrow|swallow|eagle/).length).toBeLessThan(3);
});

it('butterflies keep about the player, over the ground and out of the houses, by day', async () => {
	const g = game(road(20), 20);
	const scene = new Scene();
	const run = butterflies(g, scene);
	const them = () => named(scene, /butterfly/);
	let high = 0;
	await runs(run, g, 60, () => {
		for (const { position: p } of them()) {
			expect(p.y).toBeGreaterThan(footing.ground(new Vector3(p.x, 0, p.z), 0, -Infinity) - 0.06);
			expect(housed(p.x, p.z)).toBe(false);
			high = Math.max(high, p.y - height(p.x, p.z));
		}
	});
	expect(them().length).toBe(7);
	expect(high).toBeGreaterThan(0.8);
	const land = new Land().add(...them());
	land.updateMatrixWorld();
	for (const { matrixWorld, position } of land.children) expect(new Vector3().setFromMatrixPosition(matrixWorld).distanceTo(position)).toBeLessThan(0.01);
	scene.add(...land.children);
	expect(new Set(them().map((o) => (o.children[0] as Object3D).name)).size).toBeGreaterThan(1);
	heavens.uNight.value = 1;
	for (let i = 0; i < 8; i++) {
		g.stage.camera.rotation.y = (i * Math.PI) / 4;
		await runs(run, g, 0.1);
	}
	expect(them().length).toBe(0);
});
