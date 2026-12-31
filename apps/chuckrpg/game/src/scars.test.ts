import { describe, expect, it } from 'vitest';
import { ShaderMaterial, Vector3, type InstancedMesh } from 'three';
import { Boulders } from './boulders';
import { GIRTH } from './horse';
import { SCARS, scars, type Scar } from './scars';
import { strata } from './strata';
import { HAMLET, OUTCROPS, STEEP, ground, height, planted, road, shore, trodden, uphill, type Boulder } from './valley';

const land = { height, road, free: OUTCROPS.map(({ x, z, w }) => ({ x, z, r: w / 2 + 3 })) };
const sides = [-1, 1] as const;
const stretches = Array.from({ length: 42 }, (_, i) => i - 21);
const all: Scar[] = stretches.flatMap((j) => sides.flatMap((s) => scars(land, j, s)));

const placed = [0, -900].flatMap((z) => strata({ x: road(z), z }, 450));

describe('the beds of rock in the walls beside the road', () => {
	it('come out of the long walls at either end of the valley, and not of its open middle', () => {
		const between = (a: number, b: number) => all.filter((s) => s.z > a && s.z < b).length;
		expect(between(255, 480)).toBeGreaterThan(200);
		expect(between(-280, -200)).toBeGreaterThan(40);
		expect(between(-60, 60)).toBe(0);
	});

	it('leave the road and its verge free', () => {
		for (const s of all) expect(Math.abs(s.x - road(s.z)) - s.r).toBeGreaterThan(8 + GIRTH);
	});

	it('are set in the slope, so that none stands clear of it', () => {
		for (const s of all) expect(height(s.x, s.z)).toBeGreaterThan(s.y);
	});

	it('are the same each time, whichever stretch is asked for first', () => {
		const again = [...stretches].reverse().flatMap((j) => sides.flatMap((s) => scars(land, j, s)));
		const by = (a: Scar, b: Scar) => a.own - b.own || a.x - b.x;
		expect(again.sort(by)).toEqual([...all].sort(by));
		for (const j of stretches) for (const s of scars(land, j, 1)) expect(Math.abs(s.z - (j + 0.5) * SCARS.each)).toBeLessThan(SCARS.each);
	});

	it('come out only where it is too steep to climb, as whoever follows gets no further than their row', () => {
		const lean = (s: Scar) => Math.hypot(height(s.x + 2, s.z) - height(s.x - 2, s.z), height(s.x, s.z + 2) - height(s.x, s.z - 2)) / 4;
		for (const s of all) expect(lean(s)).toBeGreaterThan(STEEP[1]);
	});

	it('are where nobody who walks up to the wall can touch one', () => {
		const touched: string[] = [];
		for (let z = -1300; z <= 440; z += 0.75)
			for (const side of sides) {
				const at = { x: road(z) + side * 8, z };
				const about = placed.filter((s) => Math.abs(s.z - z) < 25 && Math.abs(s.x - at.x) < 45);
				for (let t = 0; t < 400 && about.length; t++) {
					const [dx, dz] = uphill({ x: at.x, y: ground(at), z: at.z }, side * 0.06, 0);
					if (Math.hypot(dx, dz) < 1e-3) break;
					[at.x, at.z] = [at.x + dx, at.z + dz];
					const near = about.find((s) => Math.hypot(s.x - at.x, s.z - at.z) < s.r);
					if (near) touched.push(`${near.x.toFixed(1)},${near.z.toFixed(1)}`);
				}
			}
		expect(new Set(touched).size, [...new Set(touched)].join(' ')).toBe(0);
	});

	it('are drawn of coarser blocks than crags', () => {
		const group = new Boulders(new ShaderMaterial());
		const corners = (all: readonly Boulder[]) => {
			group.lie(all);
			group.look(new Vector3(placed[0].x, 0, placed[0].z));
			return Math.max(...(group.children as InstancedMesh[]).filter((m) => m.visible).map((m) => m.geometry.getAttribute('position').count));
		};
		const { bed: _, ...crag } = placed[0];
		expect(corners([placed[0]])).toBeLessThan(corners([crag]) / 2);
	});

	it('stand clear of trees and of water', () => {
		const trees = [0, -900].flatMap((z) => planted({ x: 0, z }));
		for (const s of placed) {
			expect(trees.some((t) => Math.hypot(t.x - s.x, t.z - s.z) < s.r)).toBe(false);
			expect(shore(s.x, s.z)).toBeGreaterThan(s.r + 5);
		}
	});

	it('stand clear of every house, lane and green, and of what else is trodden', () => {
		for (const s of placed) {
			for (const h of HAMLET) expect(Math.hypot(h.x - s.x, h.z - s.z), `${h.house} ${s.x},${s.z}`).toBeGreaterThan(s.r + 20);
			for (let a = 0; a < 6.28; a += 0.4) for (const out of [0, 0.5, 1]) expect(trodden(s.x + Math.cos(a) * s.r * out, s.z + Math.sin(a) * s.r * out)).toBeGreaterThan(4);
		}
	});

	it('leave the ore in those walls to be got at', () => {
		const held = OUTCROPS.filter((o) => all.some((s) => Math.hypot(s.x - o.x - Math.sin(o.yaw) * 2, s.z - o.z - Math.cos(o.yaw) * 2) < s.r + o.w / 2 + 0.6));
		expect(held.map((o) => `${o.ore} ${o.x.toFixed()},${o.z.toFixed()}`)).toEqual([]);
	});
});
