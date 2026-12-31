import { BufferAttribute, BufferGeometry, Group, Matrix4, Mesh, type Object3D, type ShaderMaterial, type Texture, type WebGLRenderer } from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
import { applePage, seated } from './apples';
import { STILL } from './day';
import { file } from './files';
import { surface } from './psx';
import { ivyPage, leaved, type Climber } from './ivy';
import { housed, parted, type Nest } from './nest';
import { build, raised, take } from './outdoors';
import type { Spot } from './dungeon';
import { casts } from './shadow';
import { carried, furnished, goods, household, settled } from './household';
import { gather, type Item, type Tag } from './things';
import { trinket } from './trinkets';
import PLANS from './houses.json';
import { HAMLET, floor, founded, type Stand } from './valley';
import { glass, glazed, warmth } from './glass';
import { stays } from './resting';
import { Rising } from './rising';

/** What is stood on in each house, fetched with it. */
const STANDS = import.meta.glob<{ default: Stand }>('./stands/*.json');
/** The ivy on each, fetched with it. */
const CLIMBS = import.meta.glob<{ default: Climber[] }>('./climbs/*.json');
/** How near a house the player comes before it is fetched, in metres. */
const FETCH = 110;
/** How far from a house it is no longer drawn, in metres: from here the land hides nearly all of them from the road, and haze a third of the rest. It is kept, and drawn again a little nearer. */
export const LEFT = 450;
const BACK = LEFT - 20;
/** Whether a house `far` metres off is drawn, by whether it `was`. */
export const drawn = (far: number, was: boolean): boolean => far < (was ? LEFT : BACK);
/** How long what is stood on in the houses is waited for, in milliseconds. */
const LATE = 15_000;
/** How near a house what is within it is drawn, in metres. */
const SEEN = 50;
const within = (house: string) => goods(PLANS[house as keyof typeof PLANS]);
/** What is within one house of the village, at its place in `HAMLET`: each draw of it and the things in that draw. */
export interface Room {
	at: number;
	draws: { mesh: Mesh; items: Item[] }[];
}
/** The village's houses, each fetched once the player comes near it, and furnished with what the dungeon has, drawn on its `page`; what is within each is in `rooms` once it is, and the nests in their ivy in `nests`. */
export function hamlet(page: Texture, renderer: Pick<WebGLRenderer, 'initTexture'>): { all: Group; rooms: Room[]; nests: Nest[]; near(x: number, z: number): void; /** Waits for what is stood on in the houses about a place, but not for long. */ stood(at: Spot): Promise<unknown>; /** Shows the next of what has come, whoever looks. */ comes(): void; /** Whether the walls of a house stand, by its place in `HAMLET`. */ up(i: number): boolean; /** Whether those of every house about the player do. */ whole(): boolean } {
	const all = new Group();
	// One of each kind of house surface, drawn by nothing, so that their programs are made with the rest before play.
	const stand = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(9), 3)).setAttribute('normal', new BufferAttribute(new Float32Array(9), 3)).setAttribute('uv', new BufferAttribute(new Float32Array(6), 2)).setAttribute('aOpen', new BufferAttribute(new Float32Array(3), 1));
	const homely = surface({ map: page, open: STILL });
	const lived = new Map<string, ShaderMaterial>();
	/** What the furniture of a kind of house is made of. */
	const lining = (house: string) => {
		const warm = warmth(house);
		if (warm && !lived.has(house)) lived.set(house, surface({ map: page, open: STILL, warm }));
		return lived.get(house) ?? homely;
	};
	const early = [...[false, true].map((cut) => surface({ cut, open: STILL, baked: !cut })), homely, glass()].map((look) => Object.assign(new Mesh(stand, look), { frustumCulled: false }));
	all.add(...early);
	const green = surface({ map: ivyPage(), cut: true, open: STILL });
	const grown = new Map<string, Promise<Mesh>>();
	const climbs = new Map<string, Climber[]>();
	const nests: Nest[] = [];
	const ivied = (house: string) => {
		if (!grown.has(house)) grown.set(house, CLIMBS[`./climbs/${house}.json`]().then(({ default: plants }) => {
			climbs.set(house, plants);
			return casts(new Mesh(leaved(parted(plants, PLANS[house as keyof typeof PLANS].ground)), green));
		}));
		return grown.get(house)!;
	};
	const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
	const asked = new Set<string>();
	const shown: { at: number; one: Object3D }[] = [];
	/** All of each house, by its place in `HAMLET`, and whether it is drawn. */
	const steads = HAMLET.map(() => ({ parts: [] as Object3D[], drawn: true }));
	const made = new Map<string, Promise<Object3D>>();
	const shells = new Map<string, ReturnType<typeof take>>();
	const model = (house: string) => {
		if (!made.has(house))
			made.set(
				house,
				loader.loadAsync(file(`models/houses/${house}.glb`)).then(({ scene }) => {
					const walls: Mesh[] = [];
					scene.traverse((o) => {
						if (!(o instanceof Mesh)) return;
						const was = o.material as { map?: Texture | null; alphaTest?: number };
						const sky = o.geometry.getAttribute('color');
						if (sky) {
							o.geometry.setAttribute('aOpen', new BufferAttribute(Float32Array.from({ length: sky.count }, (_, i) => sky.getX(i)), 1));
							o.geometry.deleteAttribute('color');
						}
						const cut = (was.alphaTest ?? 0) > 0;
						o.material = surface({ map: was.map ?? undefined, cut, open: sky ? STILL : undefined, warm: warmth(house), baked: !!sky && !cut });
						if (!cut) walls.push(o);
					});
					scene.updateMatrixWorld(true);
					// What flies meets a window as it does a wall, so its boards stay in this.
					shells.set(house, take(walls.map((o) => o.clone())));
					casts(scene);
					glazed(house, scene, walls);
					return scene;
				}),
			);
		return made.get(house)!;
	};
	// The rest of what the template set within it, each thing on what stands where it was set now, as one draw of what is cut out of its picture, one of what is not and one of its apples, which are the game's own.
	const things = new Map<string, Promise<{ geometry: BufferGeometry; tag?: Tag; map: Texture; cut: boolean }[]>>();
	const kept = (house: string) => {
		if (!things.has(house))
			things.set(
				house,
				loader.loadAsync(file(`models/houses/${house}_within.glb`)).then(({ scene }) => {
					scene.updateMatrixWorld(true);
					const all: { geometry: BufferGeometry; tag?: Tag; map: Texture; cut: boolean }[] = [];
					scene.traverse((o) => {
						if (!(o instanceof Mesh)) return;
						const g = o.geometry as BufferGeometry;
						const plain = (name: string, size: number) => {
							const a = g.getAttribute(name);
							const out = new Float32Array(a.count * size);
							for (let i = 0; i < a.count; i++) for (let k = 0; k < size; k++) out[i * size + k] = a.getComponent(i, k);
							return new BufferAttribute(out, size);
						};
						const geometry = new BufferGeometry().setAttribute('position', plain('position', 3)).setAttribute('normal', plain('normal', 3)).setAttribute('uv', plain('uv', 2)).setAttribute('aOpen', plain('color', 1)).setIndex(Array.from(g.index!.array));
						geometry.applyMatrix4(o.matrixWorld);
						const was = o.material as { map?: Texture | null; alphaTest?: number };
						all.push({ geometry, tag: 'id' in g.userData ? (g.userData as Tag) : undefined, map: was.map!, cut: (was.alphaTest ?? 0) > 0 });
					});
					return all;
				}),
			);
		return things.get(house)!;
	};
	const set = (house: string, all: Awaited<ReturnType<typeof kept>>) => {
		const own = within(house);
		const now = settled(own);
		return (['whole', 'cut', 'apples'] as const).flatMap((kind) => {
			const cut = kind === 'cut';
			const some = all.flatMap(({ geometry: was, tag, cut: c }) => {
				const fruit = !!tag && trinket(tag.name).ref === 'apple';
				if (fruit ? kind !== 'apples' : kind === 'apples' || c !== cut) return [];
				const geometry = fruit ? seated(tag, was) : was;
				if (tag?.on === undefined || tag.top === undefined) return [{ geometry, tag }];
				const by = carried(own, now, { on: tag.on, top: tag.top, x: tag.x, z: tag.z, half: tag.half });
				return by ? [{ geometry: geometry.clone().applyMatrix4(new Matrix4().makeTranslation(...by)), tag: { ...tag, x: tag.x + by[0], y: tag.y + by[1], z: tag.z + by[2] } }] : [];
			});
			if (!some.length) return [];
			const { geometry, items } = gather(some);
			return [{ mesh: new Mesh(geometry, kind === 'apples' ? surface({ map: applePage(), open: STILL, warm: warmth(house), shine: 0.6 }) : surface({ map: all[0].map, cut, open: STILL, warm: warmth(house) })), items }];
		});
	};
	const put = (scene: Object3D, i: number) => {
		const one = scene.clone();
		one.position.set(HAMLET[i].x, floor(i), HAMLET[i].z);
		one.rotation.y = HAMLET[i].yaw;
		one.visible = steads[i].drawn;
		steads[i].parts.push(one);
		all.add(stays(one));
		return one;
	};
	const rooms: Room[] = [];
	// One thing a frame: a page takes the graphics card long enough by itself.
	const rising = new Rising(SEEN);
	const plans: Promise<void>[] = [];
	return {
		comes: () => rising.next(),
		up: (i) => rising.up(i),
		whole: () => rising.whole(SEEN),
		all,
		rooms,
		nests,
		stood({ x, z }) {
			this.near(x, z);
			return Promise.race([Promise.allSettled(plans), new Promise((go) => setTimeout(go, LATE))]);
		},
		near(x, z) {
			build();
			for (const one of early) one.visible = false;
			HAMLET.forEach((stead, i) => {
				const key = `${i}`;
				const far = Math.hypot(stead.x - x, stead.z - z);
				rising.goes(i, far);
				const shows = drawn(far, steads[i].drawn);
				if (shows !== steads[i].drawn) for (const part of steads[i].parts) part.visible = shows;
				steads[i].drawn = shows;
				if (asked.has(key) || far > FETCH) return;
				asked.add(key);
				plans.push(STANDS[`./stands/${stead.house}.json`]?.().then(({ default: plan }) => founded(i, furnished(plan, within(stead.house)))));
				ivied(stead.house).then((mesh) =>
					rising.then(i, 'on', () => {
						put(mesh, i);
						const nest = housed(i, climbs.get(stead.house)!);
						if (nest) nests.push(nest);
					}),
				);
				model(stead.house).then((scene) => {
					const pages = new Set<Texture>();
					scene.traverse((o) => void (o instanceof Mesh && pages.add((o.material as ShaderMaterial).uniforms.map.value)));
					rising.walls(i, [
						...[...pages].filter((one) => one.image).map((one) => () => renderer.initTexture(one)),
						() => {
							put(scene, i);
							raised(i, shells.get(stead.house)!);
						},
					]);
					// What is within throws no shadow the sun is let in to show.
					if (within(stead.house).length) rising.then(i, 'within', () => void shown.push({ at: i, one: put(new Mesh(household(within(stead.house)), lining(stead.house)), i) }));
					if (PLANS[stead.house as keyof typeof PLANS].within) kept(stead.house).then((all) =>
						rising.then(i, 'within', () => {
							const draws = set(stead.house, all).map(({ mesh, items }) => ({ mesh: put(mesh, i) as Mesh, items }));
							for (const { mesh } of draws) shown.push({ at: i, one: mesh });
							rooms.push({ at: i, draws });
						}),
					);
				}).catch((e) => {
					rising.fails(i);
					console.warn('no house', stead.house, e);
				});
			});
			for (const { at, one } of shown) one.visible = Math.hypot(HAMLET[at].x - x, HAMLET[at].z - z) < SEEN;
		},
	};
}
