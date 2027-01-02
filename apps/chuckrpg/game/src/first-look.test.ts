import { readFileSync, readdirSync } from 'node:fs';
import { createWorld } from 'bitecs';
import { Matrix4, PerspectiveCamera, Scene, Sphere, Texture, Vector3, type Object3D, type Quaternion, type SkinnedMesh } from 'three';
import type { GLTF } from 'three/addons/loaders/GLTFLoader.js';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { beforeAll, expect, it, vi } from 'vitest';
import { Pack } from './pack';
import { FOLK } from './folk';
import type { Game } from './game';
import { ground } from './valley';

const loaded = new Map<string, GLTF>();
vi.mock('three/addons/loaders/GLTFLoader.js', async (real) => {
	const { GLTFLoader } = await real<typeof import('three/addons/loaders/GLTFLoader.js')>();
	return {
		GLTFLoader: class extends GLTFLoader {
			async loadAsync(url: string): Promise<GLTF> {
				const name = url.split('/').at(-1)!.replace('.glb', '');
				const file = readFileSync(new URL(`../public/models/${name}.glb`, import.meta.url));
				const gltf = await this.parseAsync(file.buffer.slice(file.byteOffset, file.byteOffset + file.byteLength) as ArrayBuffer, '');
				loaded.set(name, gltf);
				return gltf;
			}
		},
	};
});
vi.mock('three', async (real) => ({ ...(await real<typeof import('three')>()), TextureLoader: class { loadAsync = async () => new Texture(); } }));

const page = { width: 4, height: 4 };
const pen = new Proxy({}, { get: (_, name) => (name === 'getImageData' ? () => ({ ...page, data: new Uint8ClampedArray(64) }) : () => undefined), set: () => true });
Object.assign(globalThis, { self: globalThis, createImageBitmap: async () => ({ ...page, close: () => {} }), ImageData: class { constructor(readonly data: Uint8ClampedArray) {} } });
vi.stubGlobal('document', { createElement: () => ({ ...page, getContext: () => pen }) });

const skins = (of: Object3D): SkinnedMesh[] => {
	const all: SkinnedMesh[] = [];
	of.traverse((o) => (o as SkinnedMesh).isSkinnedMesh && all.push(o as SkinnedMesh));
	return all;
};
/** Those that three would pose corner by corner on the frame that first draws them. */
const bare = (of: Object3D): string[] => skins(of).filter((m) => m.boundingSphere === null).map((m) => `${m.name || m.material.constructor.name} ${m.geometry.getAttribute('position').count}`);

const world = new Scene();
let game: Game;
beforeAll(async () => {
	const [{ load }, { anatomy }, { style }] = await Promise.all([import('./figures'), import('./cuts'), import('./swing')]);
	const figures = await load(...(['character', 'fights', 'skeleton', 'triceratops', 'keeper', 'armour', 'hair', 'rolls'].map((n) => `${n}.glb`) as Parameters<typeof load>));
	const rig = figures.body.skeleton;
	const kinds = Object.fromEntries((['bandit', 'skeleton'] as const).map((k) => [k, { body: anatomy(figures.shapes[k].body, rig), outline: anatomy(figures.shapes[k].outline, rig), skin: figures.shapes[k].skin, inside: figures.body.material }]));
	const looks = { get: () => ({ ...kinds.bandit, look: FOLK[0].look }) };
	const fist = new Map<string, Quaternion>();
	game = {
		ecs: createWorld(), figures, kinds, looks, fights: style(figures.clip), hands: { left: { fist, grip: { matrix: new Matrix4() } }, right: { fist } }, ground: { ground: () => 0, collide: () => {}, struck: () => null },
		stage: { world, camera: new PerspectiveCamera(), renderer: { compileAsync: async () => {} } }, pack: new Pack(), keeps: [], resumes: null, feet: new Vector3(0, 0, 60), hours: 12, herd: [], life: { dead: null }, keys: new Set(), later: [],
	} as unknown as Game;
}, 180_000);

it.each([['a villager', 'smith', 'bandit', 'foe'], ['a raider', 'raider', 'skeleton', 'foe'], ['another player', 'fellow 1', 'bandit', 'ally']] as const)('%s, all they wear and their hair can be sorted before they are first drawn, about where they are', async (_, id, kind, side) => {
	const { muster } = await import('./systems/foes');
	const at = new Scene();
	Object.assign(game.stage, { world: at });
	const { foe, body } = muster(game, { id, kind, at: { x: 0, z: 0 }, yaw: 0, gone: 0 }, side, []);
	const { worn, covers } = game.figures.clothe(body.body, ['long-cloak', 'leather-vest', 'green-trousers', 'leather-boots'], foe.blood, body.look);
	body.dress(worn, covers);
	expect(skins(at).length).toBeGreaterThan(kind === 'bandit' ? 7 : 5);
	expect(bare(at)).toEqual([]);
	at.updateMatrixWorld(true);
	for (const mesh of skins(at)) {
		if (!mesh.geometry.getAttribute('position')?.count || mesh.bindMode === 'detached') continue;
		const { center, radius } = mesh.boundingSphere!;
		mesh.boundingSphere = new Sphere();
		mesh.computeBoundingSphere();
		expect(center.distanceTo(mesh.boundingSphere.center), 'as far off as by its own corners').toBeLessThan(0.9);
		expect(radius).toBeGreaterThan(mesh.boundingSphere.radius);
	}
});

it.each(['wolf', 'horse', 'robin', 'bee', 'bat', 'spider', 'eagle', 'butterfly1'] as const)('a %s can be too, and so can each copy of it', async (name) => {
	const [{ wolves }, { horses }, { birds }, { insects }, { bats }, { spiders }, { fowls }, { butterflies }] = await Promise.all([import('./systems/wolves'), import('./systems/horses'), import('./systems/birds'), import('./systems/insects'), import('./systems/bats'), import('./systems/spiders'), import('./systems/fowls'), import('./systems/butterflies')]);
	const scene = new Scene();
	const below = { ...game, warren: { footing: game.ground }, stage: { ...game.stage, world: scene } } as unknown as Game;
	const run = { wolf: () => wolves(game, scene), horse: () => horses(game, scene), robin: () => birds(game, scene, []), bee: () => insects(game, scene), bat: () => bats(below), spider: () => spiders(below), eagle: () => fowls(game, scene), butterfly1: () => butterflies(game, scene) }[name]!();
	run(1 / 60, 0);
	await vi.waitFor(() => expect(loaded.has(name)).toBe(true), 20_000);
	await new Promise((r) => setTimeout(r, 50));
	const { scene: model } = loaded.get(name)!;
	expect(skins(model).length).toBeGreaterThan(0);
	expect([...bare(model), ...bare(clone(model)), ...bare(scene)]).toEqual([]);
});

it('and so can each keeper and beast, and whatever else is made with bones', () => {
	for (const { scene } of [game.figures.keeper, game.figures.beast]) expect(bare(scene)).toEqual([]);
	const here = new URL('.', import.meta.url);
	const makes = (readdirSync(here, { recursive: true }) as string[]).filter((f) => f.endsWith('.ts') && !/\.(test|fixture)\.ts$/.test(f)).flatMap((f) =>
		readFileSync(new URL(f, here), 'utf8').split('\n').filter((l) => /new SkinnedMesh\(/.test(l) && !/sorts\(new SkinnedMesh\(/.test(l)).map((l) => `${f}: ${l.trim()}`));
	// The golem has a sphere of its own, and the other is never drawn.
	expect(makes.map((m) => m.split(':')[0]).sort()).toEqual(['game.ts', 'golem.ts']);
});
