import { createWorld } from 'bitecs';
import { BufferGeometry, Material, Object3D, PerspectiveCamera, Scene, SkinnedMesh, Skeleton, Texture, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { DENS } from '../den';
import { Carries, Struck, type Game } from '../game';
import type { Led } from '../online/herd';
import { ground } from '../valley';
import { Wolf } from '../wolf';
import { rig } from '../rig.fixture';
import { CELL, act, layout, takeAll, toggle } from '../menu';
import { Drops } from '../loot';
import { Pack } from '../pack';
import { pelt, ruins, skins, wolves } from './wolves';

const model = await rig('wolf');
vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		loadAsync() {
			const scene = model.body();
			// As the loader names them.
			scene.traverse((o) => void (o.name = o.name === 'wolf' ? 'hull' : o.name.replace(/\s/g, '_').replace(/[[\].:/]/g, '')));
			const mesh = Object.assign(new SkinnedMesh(new BufferGeometry(), Object.assign(new Material(), { map: new Texture() })), { name: 'wolf' });
			mesh.bind(new Skeleton([]));
			scene.add(mesh);
			return Promise.resolve({ scene, animations: model.clips, parser: { associations: new Map() } });
		}
	},
}));
vi.mock('three', async (real) => ({ ...(await real<typeof import('three')>()), TextureLoader: class { loadAsync() { return Promise.resolve(new Texture()); } } }));
vi.mock('../psx', async (real) => ({ ...(await real<typeof import('../psx')>()), surface: () => new Material() }));
vi.mock('../sever', async (real) => ({ ...(await real<typeof import('../sever')>()), Anatomy: class {}, Remains: class { seams = { cuts: [], beyond: [] }; show() {} dispose() {} } }));

const DEAD = { x: DENS[0].x, y: 0, z: DENS[0].z };
const led = (does: Led['does'], begun: number): Led => ({ ...DEAD, kind: 'timber-wolf', yaw: 0, left: does === 'die' ? 0 : 1, does, begun, pace: 0 });

async function valley() {
	const all = new Map<number, Led>();
	const pieces = new Map<unknown, { x: number; z: number }>();
	const of = { get ids() { return [...all.keys()]; }, at: (id: number) => all.get(id) ?? null, takes: () => [], strike: () => {} };
	let compiled = () => {};
	const loaded = new Promise<void>((r) => (compiled = r));
	const game = {
		ecs: createWorld(), hours: 12, feet: new Vector3(DEAD.x + 5, 0, DEAD.z), life: { dead: null }, pack: {}, keeps: [], minions: [], resumes: null, numb: new Map(), awake: false, ground,
		stage: { camera: new PerspectiveCamera(), renderer: { compileAsync: async () => compiled() } }, kinds: { bandit: { inside: new Material() } }, eyes: [],
		lies: { valley: { gore: { forget: (w: unknown) => void pieces.delete(w), near: (w: unknown, at: { x: number; z: number }, far: number) => pieces.has(w) && Math.hypot(pieces.get(w)!.x - at.x, pieces.get(w)!.z - at.z) < far } } },
		flock: { of, now: 0 }, host: { maimed: new Map(), severs: () => {} },
	} as unknown as Game;
	const run = wolves(game, new Scene());
	run(1 / 30, 0);
	await loaded;
	await new Promise((r) => setTimeout(r));
	const steps = (n = 3) => { for (let i = 0; i < n; i++) run(1 / 30, 0); };
	const there = () => Struck.filter((s): s is Wolf => s instanceof Wolf);
	return { all, game, of, pieces, steps, there };
}

it('leaves a dead wolf and what came off it lying when the zone no longer tells of it, and knows it again', async () => {
	const { all, game, of, pieces, steps, there } = await valley();
	all.set(1, led('hunt', 1)).set(2, led('die', 1));
	steps();
	const dead = there().find((w) => w.fallen)!;
	pieces.set(dead, { x: DEAD.x + 1, z: DEAD.z });
	expect(there().length).toBe(2);

	all.clear();
	steps();
	expect(there()).toEqual([dead]);
	expect(pieces.has(dead)).toBe(true);

	all.set(2, led('die', 1));
	steps();
	expect(there(), 'the same body, not another on top').toEqual([dead]);

	all.set(2, led('idle', 2));
	steps();
	expect(there().length, 'another has come while it lies there').toBe(2);
	expect(pieces.has(dead)).toBe(true);

	const saves = () => { const save = { outside: {} as { wolves?: number[] } }; for (const keep of game.keeps) keep(save as never); return save.outside.wolves; };
	all.clear();
	steps();
	expect(saves()).toEqual([]);
	game.flock = null;
	steps();
	expect(saves(), 'dead for this page too, though the zone had let it go').toEqual([1]);
	expect(there()).toContain(dead);
	expect(there().filter((w) => w.fallen)).toEqual([dead]);

	game.flock = { of, now: 0 } as never;
	all.clear();
	game.feet.x += 230;
	pieces.set(dead, { x: game.feet.x, z: game.feet.z });
	steps();
	expect(there(), 'a piece of it was carried along').toEqual([dead]);
	pieces.set(dead, { x: DEAD.x, z: DEAD.z });
	steps();
	expect(there()).toEqual([]);
	expect(pieces.size).toBe(0);
});

const wide = () => new Pack({ grids: { pack: { width: 10, height: 10, placed: [] } }, worn: { by_slot: {} } });
/** A page with one dead wolf, and what the player does with its bag open. */
async function skinned() {
	const { all, game, steps, there } = await valley();
	const drops = new Drops({ ground: () => 0 } as never);
	Object.assign(game.lies.valley, { drops });
	Object.assign(game.stage, { canvas: { width: 640, height: 480 } });
	Object.assign(game, { pack: wide(), menu: null, life: { dead: null, bolster: () => {} } });
	all.set(2, led('die', 1));
	steps();
	const wolf = there().find((w) => w.fallen)!;
	const e = Struck.indexOf(wolf);
	/** Gives the first thing in the pack, as a click on it does. */
	const puts = () => {
		const { grid } = layout(640, 480, game.pack.grid, game.menu!.with!.pack.grid);
		const { x, y } = game.pack.grid.placed[0];
		Object.assign(game.menu!, { x: grid.x + (x + 0.5) * CELL, y: grid.y + (y + 0.5) * CELL });
		act(game);
	};
	const goes = { 'the player goes far off': () => (all.clear(), (game.feet.x += 230), steps()), 'another gets it up': () => void game.wolves!.takes(wolf) };
	return { drops, e, game, goes, puts };
}
const WAYS = ['the player goes far off', 'another gets it up'] as const;

it.each(WAYS)('has a pelt that was taken off a wolf and put back lie there when the wolf goes, as %s', async (way) => {
	const { drops, e, game, goes, puts } = await skinned();
	skins(game, e);
	const had = Carries[e].count('wolf-pelt');
	expect(had).toBeGreaterThan(0);
	takeAll(game);
	expect(Carries[e].grid.placed).toEqual([]);
	const all = game.pack.grid.placed.length;
	while (game.pack.grid.placed.length) puts();
	toggle(game);
	expect(Carries[e].grid.placed.length).toBe(all);
	goes[way]();
	expect(drops.items.filter(({ ref }) => ref === 'wolf-pelt').length).toBe(had);
	expect(Carries[e]).toBeUndefined();
});

it.each(WAYS)('lays nothing down that is the wolf’s own, and shuts its bag, as %s', async (way) => {
	const { drops, e, game, goes } = await skinned();
	skins(game, e);
	goes[way]();
	expect([game.menu, drops.items]).toEqual([null, []]);
});

it('has a pelt of the player’s own lie there where the wolf’s was spoiled', async () => {
	const { drops, e, game, goes, puts } = await skinned();
	ruins(game, e);
	expect(pelt(game, e).count('wolf-pelt')).toBe(0);
	game.pack.add('wolf-pelt');
	skins(game, e);
	puts();
	toggle(game);
	goes['the player goes far off']();
	expect(drops.items.map(({ ref }) => ref)).toEqual(['wolf-pelt']);
});
