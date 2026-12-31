import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { Box3, BufferAttribute, BufferGeometry, DoubleSide, Matrix4, Mesh, MeshBasicMaterial, Raycaster, Texture, TextureLoader, Vector3, type Group, type Vector4, type MeshStandardMaterial } from 'three';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { describe, expect, it, vi } from 'vitest';
import { LIT, cells, dusk, glass, glazed, glows, homes, panes, roofed, warmth, windows, without, type Window } from './glass';
import { leaved, type Climber } from './ivy';
import SHUTTERS from './shutters.json';
import { surface } from './psx';
import { HAMLET, type Stand } from './valley';

/** How many windows each kind of house has, by the kit pieces it is put together from, but for what is behind a wall: leaves that are swung open, and a window between two wings. */
const COUNT = new Map([
	['blacksmith_a', 0],
	['house_full_timber_a', 11],
	['inn', 17],
	['merchants_house_half_timber_a', 7],
	['peasant_house_medium_a', 3],
	['peasant_house_small_a', 2],
	['peasants_house_large_a', 4],
	['peasants_house_large_b', 6],
	['peasants_house_medium_b', 3],
	['viking_longhouse_a', 0],
	['viking_medium_house_a', 4],
	['viking_small_house_a', 5],
]);
const kinds = [...COUNT.keys()];

vi.spyOn(TextureLoader.prototype, 'load').mockImplementation(() => new Texture());
const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
loader.register((parser) => Object.assign(parser, { loadTextureImage: async () => new Texture() }) && { name: 'no pictures' });
const file = (house: string) => readFileSync(new URL(`../public/models/houses/${house}.glb`, import.meta.url).pathname);
/** A house as the page has it, and what is drawn whole of it, which is what boards are taken out of, apart from what is cut out of its picture, as leading is. */
async function model(house: string): Promise<{ scene: Group; walls: Mesh[]; cut: Mesh[] }> {
	const { scene } = await loader.parseAsync(Uint8Array.from(file(house)).buffer, '');
	const [walls, cut]: Mesh[][] = [[], []];
	scene.traverse((o) => {
		if (!(o instanceof Mesh)) return;
		((o.material as MeshStandardMaterial).alphaTest > 0 ? cut : walls).push(o);
		o.material = new MeshBasicMaterial({ side: DoubleSide });
	});
	scene.updateMatrixWorld(true);
	return { scene, walls, cut };
}
/** What of these meshes is about a window. */
const about = (all: Mesh[], { at, wide }: Window) =>
	all.map((o) => {
		const [p, index] = [o.geometry.getAttribute('position'), o.geometry.getIndex()!];
		const v = new Vector3();
		const box = new Box3().setFromCenterAndSize(new Vector3(...at), new Vector3(1, 1, 1).multiplyScalar(wide + 2));
		const kept: number[] = [];
		for (let t = 0; t < index.count; t += 3) {
			const corners = [0, 1, 2].map((k) => index.getX(t + k));
			if (new Box3().setFromPoints(corners.map((k) => v.clone().fromBufferAttribute(p, k).applyMatrix4(o.matrixWorld))).intersectsBox(box)) kept.push(...corners);
		}
		const mesh = new Mesh(new BufferGeometry().setAttribute('position', p).setIndex(kept), o.material);
		mesh.matrixWorld.copy(o.matrixWorld);
		return mesh;
	});
/** A place in a window: a share of half its width to one side, of half its height up, and metres out of the house. */
const place = ({ at, out, wide, high }: Window, across: number, up: number, before: number) =>
	new Vector3(at[0] + (out[2] * across * wide) / 2 + out[0] * before, at[1] + (up * high) / 2, at[2] - (out[0] * across * wide) / 2 + out[2] * before);

describe('the light in the windows', () => {
	it('is there from six until half past ten, and at no other hour', () => {
		for (const day of [0, 24, 24 * 90]) {
			for (const hour of [0, 6, 12, 17.9, 18, 22.5, 23, 23.99]) expect(glows(day + hour), `${hour}`).toBe(0);
			for (const hour of [LIT.from + LIT.over, 20, LIT.to - LIT.over]) expect(glows(day + hour), `${hour}`).toBeCloseTo(1, 9);
		}
	});

	it('comes and goes softly', () => {
		const second = 1 / 60;
		for (let hour = 0; hour < 24; hour += second) expect(Math.abs(glows(hour + second) - glows(hour)), `${hour}`).toBeLessThan(0.12);
	});

	it('goes by the hour alone, so a jump of it is followed at once, by one value for every pane', () => {
		const { uPanes } = glass().uniforms;
		expect(glass()).toBe(glass());
		for (const [hour, night, glow, day] of [[12, 0, 0, 1], [20, 0.75, 1, 0.25], [23, 1, 0, 0], [24 + 19, 1, 1, 0], [24 + 7, 0, 0, 1]]) {
			dusk(hour, night);
			expect(uPanes.value.toArray(), `${hour}`).toEqual([glow, day]);
		}
	});
});

it('triangles are taken out by runs, and the rest keep their order', () => {
	const index = Uint16Array.from({ length: 18 }, (_, i) => i);
	expect([...without(index, [1, 2, 1, 1])]).toEqual([0, 1, 2, 9, 10, 11, 15, 16, 17]);
	expect([...without(index, [0, 5])]).toEqual([15, 16, 17]);
	expect(index.length).toBe(18);
});

describe('the windows', () => {
	it('are known for every kind of house in the village', () => {
		for (const { house } of HAMLET) expect(kinds).toContain(house);
		for (const house of kinds) expect(windows(house).length, house).toBe(COUNT.get(house));
	});

	it.each(kinds.filter((house) => COUNT.get(house)))('of %s all have glass, and nothing else in them', async (house) => {
		const { scene, walls, cut } = await model(house);
		const all = [...walls.map((o) => new Mesh().copy(o)), ...cut];
		for (const [k, o] of walls.entries()) all[k].matrixWorld.copy(o.matrixWorld);
		glazed(house, scene, walls);
		const ray = new Raycaster();
		ray.far = 0.3;
		/** What share of the looks at a window from without are stopped before or at its panes. */
		const stopped = (w: Window, meshes: Mesh[]) => {
			const by = about(meshes, w);
			let n = 0;
			for (let a = -0.85; a < 0.9; a += 0.1)
				for (let b = -0.85; b < 0.9; b += 0.1) {
					ray.set(place(w, a, b, 0.2), new Vector3(...w.out).negate());
					if (ray.intersectObjects(by, false).length) n++;
				}
			return n / 18 ** 2;
		};
		for (const [i, w] of windows(house).entries()) {
			expect(stopped(w, all), `${i} was shut`).toBeGreaterThan(0.9);
			// Their frames and bars are before up to half of it.
			expect(stopped(w, walls), `${i} is open`).toBeLessThan(0.55);
		}
	});

	it.each(kinds.filter((house) => COUNT.get(house)))('of %s lose the boards that were found in the model there is now', async (house) => {
		const { model: of, gone } = SHUTTERS[house as keyof typeof SHUTTERS];
		expect(createHash('sha256').update(file(house)).digest('hex'), 'bake/shutters.mjs is owed').toBe(of);
		const { scene, walls } = await model(house);
		const was = walls.map((o) => o.geometry);
		glazed(house, scene, walls);
		expect(walls.map((o) => o.geometry !== was[0])).toEqual([gone.length > 0]);
		expect(gone.length > 0).toBe(house !== 'inn');
		for (const [k, { geometry }] of walls.entries()) {
			expect(was[k].boundingSphere).not.toBeNull();
			expect([geometry.boundingSphere, geometry.boundingBox]).toEqual([was[k].boundingSphere, was[k].boundingBox]);
		}
	});

	it('have light in the rooms behind them for as long as they glow, and in no other house', () => {
		expect(kinds.filter((house) => homes(house))).toEqual(kinds.filter((house) => COUNT.get(house) && house !== 'inn'));
		const [home, plain] = ['peasant_house_small_a', 'blacksmith_a'].map((house) => surface({ open: 1, warm: warmth(house) }).uniforms.uWarm.value as Vector4);
		const at = (hours: number) => (dusk(hours, 1), Math.hypot(home.x, home.y, home.z));
		const full = at(20.5);
		expect(full).toBeGreaterThan(0.3);
		for (let hours = 0; hours < 24; hours += 0.1) expect(at(hours)).toBeCloseTo(full * glows(hours));
		dusk(20.5, 1);
		expect(home.w).toBe(0);
		roofed(0.5);
		dusk(20.5, 1);
		expect([home.w, plain.length()]).toEqual([0.5, 0]);
		roofed(0);
	});

	it('stay boarded in another model than their boards were found in', () => {
		const wall = new Mesh(new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(9), 3)).setIndex([0, 1, 2]));
		const was = wall.geometry;
		glazed('peasant_house_small_a', new Mesh(), [wall]);
		expect(wall.geometry).toBe(was);
	});

	it.each(kinds.filter((house) => COUNT.get(house)))('of %s have panes that fill them, seen from both sides', (house) => {
		const all = windows(house);
		const g = panes(all);
		const [at, normal, uv] = ['position', 'normal', 'uv'].map((name) => g.getAttribute(name));
		const v = (a: typeof at, i: number) => new Vector3().fromBufferAttribute(a as BufferAttribute, i);
		let n = 0;
		for (const w of all) {
			const [across, up] = cells(w);
			for (const way of [1, -1]) {
				let area = 0;
				for (const end = n + across * up * 6; n < end; n += 3) {
					const [a, b, c] = [v(at, n), v(at, n + 1), v(at, n + 2)];
					const face = b.clone().sub(a).cross(c.sub(a));
					const out = new Vector3(...w.out).multiplyScalar(way);
					area += face.length() / 2;
					expect(face.normalize().dot(out)).toBeCloseTo(1, 4);
					for (let k = 0; k < 3; k++) {
						expect(v(normal, n + k).dot(out)).toBeCloseTo(1, 5);
						expect(uv.getX(n + k)).toBeLessThanOrEqual(0.5);
						expect(uv.getY(n + k) * 2 - (way > 0 ? 1 : 0)).toBeGreaterThanOrEqual(0);
						expect(uv.getY(n + k) * 2 - (way > 0 ? 1 : 0)).toBeLessThanOrEqual(1);
					}
				}
				expect(area).toBeCloseTo(w.wide * w.high, 3);
			}
		}
		expect(n).toBe(at.count);
	});

	it.each(kinds.filter((house) => COUNT.get(house)))('of %s face out of it', async (house) => {
		const { default: plan } = (await import(`./stands/${house}.json`)) as { default: Stand };
		const shut = Buffer.from(plan.indoors!, 'base64');
		const within = (p: Vector3) => shut[Math.floor((p.z - plan.z) / plan.cell) * plan.nx + Math.floor((p.x - plan.x) / plan.cell)] === 1;
		for (const [i, w] of windows(house).entries()) expect(within(place(w, 0, 0, 1.5)), `${i}`).toBe(false);
	});

	it.each(kinds.filter((house) => COUNT.get(house)))('of %s have little ivy before them', async (house) => {
		const { default: plants } = (await import(`./climbs/${house}.json`)) as { default: Climber[] };
		const green = new Mesh(leaved(plants), new MeshBasicMaterial({ side: DoubleSide }));
		const { walls } = await model(house);
		const ray = new Raycaster();
		ray.far = 0.6;
		for (const [i, w] of windows(house).entries()) {
			const near = about(walls, w);
			let [seen, grown] = [0, 0];
			for (let a = -0.95; a < 1; a += 0.1)
				for (let b = -0.95; b < 1; b += 0.1) {
					ray.set(place(w, a, b, 0.6), new Vector3(...w.out).negate());
					const wall = ray.intersectObjects(near, false)[0]?.distance ?? Infinity;
					if (wall < 0.45) continue;
					seen++;
					if (ray.intersectObject(green, false).length) grown++;
				}
			expect(grown, `${i}`).toBeLessThanOrEqual(seen / 4);
		}
	});
});
