import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { BufferGeometry } from 'three';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { bake, print, skins, type Baked, type Skin } from './cuts.bake';
import { unbundled } from './cuts';
import { cutting, opened, packed, suits } from './cutting';
import { CUTS, Seams } from './sever';

const at = (model: string) => new URL(`../public/models/${model}.glb`, import.meta.url).pathname;

describe('the cuts the build makes', () => {
	let [dir, all, some, first] = ['', [] as Skin[], [] as Skin[], null as unknown as Baked];
	beforeAll(async () => {
		dir = await mkdtemp(join(tmpdir(), 'cuts-'));
		all = await skins(at);
		some = ['body', 'long-cloak@body', 'wolf', 'vanguard-helm@body'].map(named);
		first = await bake(some, dir, 'code');
	}, 180_000);
	afterAll(() => rm(dir, { recursive: true }));
	const named = (node: string) => all.find((s) => s.node === node)!;
	const plans = () => unbundled(Uint8Array.from(first.file).buffer);

	it('are of everything that comes apart', () => {
		const names = all.map((s) => s.name).join();
		for (const file of ['character', 'armour', 'hair', 'skeleton', 'triceratops', 'wolf']) expect(names).toContain(file);
		for (const { name, geometry } of some) expect(suits(opened(plans().get(name)!), geometry), name).toBe(true);
	});

	it('are what would be worked out from nothing', () => {
		for (const node of ['body', 'long-cloak@body', 'wolf']) {
			const { name, geometry, skeleton, seams } = named(node);
			expect(plans().get(name), node).toEqual(packed(cutting(geometry, skeleton, seams)));
		}
	});

	it('are not worked out twice, unless how it is done has changed', async () => {
		const again = await bake(some, dir, 'code');
		expect(again.fresh).toEqual([]);
		expect(Buffer.compare(again.file, first.file)).toBe(0);
		expect(new Set((await bake(some.slice(3), dir, 'other code')).fresh).size).toBe(1);
	});

	it('come back from numbers as they went in', () => {
		const { geometry, skeleton, seams } = named('body');
		const plan = cutting(geometry, skeleton, seams);
		const back = opened(packed(plan));
		expect(back.rims.length).toBeGreaterThan(20);
		back.rims.forEach((r, i) => {
			expect([r.cut, [...r.edges]]).toEqual([plan.rims[i].cut, [...plan.rims[i].edges]]);
			r.way.forEach((v, k) => expect(v).toBeCloseTo(plan.rims[i].way[k], 6));
		});
		expect({ ...back, rims: 0 }).toEqual({ ...plan, rims: 0 });
	});

	it('are made again only for what a change reaches', () => {
		const moved = new Seams(CUTS.map((c) => (c.limb === 'shin_l' ? { ...c, at: c.at + 0.01 } : c)));
		const [body, helm] = [named('body'), named('vanguard-helm@body')];
		const of = ({ geometry, skeleton }: Skin, seams: Seams, g: BufferGeometry = geometry) => print(g, skeleton, seams, '');
		expect(of(body, moved)).not.toBe(of(body, body.seams));
		expect(of(helm, moved)).toBe(of(helm, helm.seams));
		const g = helm.geometry.clone();
		g.getAttribute('position').setX(0, 9);
		expect(of(helm, helm.seams, g)).not.toBe(of(helm, helm.seams));
	});
});
