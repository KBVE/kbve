import { BoxGeometry, Group, Mesh, MeshBasicMaterial, Texture, TextureLoader, type Object3D } from 'three';
import { expect, it, vi } from 'vitest';
import { hamlet } from './hamlet';
import { Rising } from './rising';
import { HAMLET } from './valley';

vi.mock('three/addons/loaders/GLTFLoader.js', () => ({
	GLTFLoader: class {
		setMeshoptDecoder() {
			return this;
		}
		async loadAsync(path: string) {
			if (path.includes('_within')) throw new Error('nothing within');
			const scene = new Group();
			for (let n = 0; n < 3; n++) scene.add(new Mesh(new BoxGeometry(), new MeshBasicMaterial({ map: new Texture({ width: 1, height: 1 } as never) })));
			scene.name = 'walls';
			return { scene };
		}
	},
}));
process.on('unhandledRejection', () => {});

it('does one thing at a time, the nearest house first and its walls before the rest of it', () => {
	const rising = new Rising(50);
	const done: string[] = [];
	const step = (what: string) => () => void done.push(what);
	for (const [i, far] of [[0, 60], [1, 10], [2, 30]]) {
		rising.goes(i, far);
		rising.then(i, 'within', step(`${i} table`));
		rising.then(i, 'on', step(`${i} ivy`));
	}
	rising.next();
	expect(done).toEqual([]);
	expect(rising.whole(50)).toBe(false);
	for (const i of [0, 2, 1]) rising.walls(i, [step(`${i} page`), step(`${i} walls`)]);
	for (let n = 1; n <= 12; n++) {
		rising.next();
		expect(done.length).toBe(n);
		expect(rising.up(1)).toBe(n >= 2);
		expect(rising.whole(50)).toBe(n >= 6);
	}
	expect(done).toEqual(['1 page', '1 walls', '1 ivy', '1 table', '2 page', '2 walls', '2 ivy', '2 table', '0 page', '0 walls', '0 ivy', '0 table']);
	rising.next();
	expect(done.length).toBe(12);
});

it('waits for no house whose walls never come', () => {
	const rising = new Rising(50);
	rising.goes(0, 5);
	expect(rising.whole(50)).toBe(false);
	rising.fails(0);
	expect(rising.whole(50)).toBe(true);
	expect(rising.up(0)).toBe(false);
});

it('shows nothing of a house of the village before its walls, and no more than one thing a frame', async () => {
	let pages = 0;
	vi.spyOn(TextureLoader.prototype, 'load').mockReturnValue(new Texture());
	const village = hamlet(new Texture(), { initTexture: () => void pages++ });
	const { x, z } = HAMLET[7];
	const early = village.all.children.length;
	const at = (o: Object3D) => HAMLET.findIndex((s) => s.x === o.position.x && s.z === o.position.z);
	const order: number[] = [];
	let [shown, had, still] = [early, 0, 0];
	for (let frame = 0; still < 40 && frame < 3000; frame++) {
		village.comes();
		village.near(x, z);
		const come = village.all.children.slice(shown);
		expect(come.length + (pages - had)).toBeLessThanOrEqual(1);
		for (const one of come) {
			const i = at(one);
			if (order.includes(i)) expect(one.name).not.toBe('walls');
			else {
				expect(one.name, `house ${i}`).toBe('walls');
				order.push(i);
			}
			expect(village.up(i)).toBe(true);
		}
		still = come.length || pages > had ? 0 : still + 1;
		[shown, had] = [village.all.children.length, pages];
		await new Promise((go) => setTimeout(go, 1));
	}
	const about = HAMLET.filter((s) => Math.hypot(s.x - x, s.z - z) <= 110).length;
	expect(order.length).toBe(about);
	expect(shown - early).toBeGreaterThan(about * 2);
	expect(village.whole()).toBe(true);
	expect(order[0]).toBe(7);
}, 60_000);
