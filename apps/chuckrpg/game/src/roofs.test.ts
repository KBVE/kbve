import { MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Flown, KITES, drape } from './kite';
import PLANS from './houses.json';
import { top } from './roofs';
import { HAMLET, floor, ground } from './valley';
import { GREENS } from './villages';

/** How near the flyer the string may brush eaves they stand right under, in metres. */
const BESIDE = 1;

describe('the roofs', () => {
	it('are as high as their houses, over them and nowhere else', () => {
		HAMLET.forEach((s, i) => {
			let most = -Infinity;
			for (let a = -s.block.w; a < s.block.w; a += 0.5) for (let b = -s.block.d; b < s.block.d; b += 0.5) {
				if (Math.abs(a) > s.block.w / 2 || Math.abs(b) > s.block.d / 2) continue;
				const [c, n] = [Math.cos(s.block.yaw), Math.sin(s.block.yaw)];
				most = Math.max(most, top(s.block.x + a * c + b * n, s.block.z - a * n + b * c));
			}
			expect(Math.abs(most - floor(i) - PLANS[s.house].high), s.house).toBeLessThan(0.6);
			expect(top(s.block.x, s.block.z) - floor(i), s.house).toBeGreaterThan(3);
		});
		for (const g of GREENS) expect(top(g.x, g.z)).toBe(-Infinity);
	});

	it('bear a string that comes down on them, taut from edge to edge', () => {
		const line = Array.from({ length: 11 }, (_, i) => new Vector3(i, 1, 0));
		drape(line, (x) => (x >= 4 && x <= 6 ? 5 - Math.abs(x - 5) : -Infinity));
		expect([line[0].y, line[10].y]).toEqual([1, 1]);
		expect(line[5].y).toBeCloseTo(5.08);
		for (let i = 1; i < 10; i++) expect(line[i - 1].y + line[i + 1].y).toBeLessThanOrEqual(2 * line[i].y + 1e-6);
		const free = Array.from({ length: 11 }, (_, i) => new Vector3(i, 9 - i / 10, 0));
		const was = free.map((p) => p.y);
		drape(free, () => 5);
		expect(free.map((p) => p.y)).toEqual(was);
	});

	it.each(HAMLET.map((s, i) => [s.house, i] as const))('of %s are cleared by a kite and its string', (_, i) => {
		const { block } = HAMLET[i];
		const look = new MeshBasicMaterial();
		let [flights, jumps] = [0, 0];
		const through: string[] = [];
		for (let side = 0; side < 4; side++) for (const blows of [0, 1, 2, 3]) {
			const [c, n] = [Math.cos(block.yaw + (side * Math.PI) / 2), Math.sin(block.yaw + (side * Math.PI) / 2)];
			const off = (side % 2 ? block.w : block.d) / 2 + 3;
			const hand = new Vector3(block.x + n * off, 0, block.z + c * off);
			if (top(hand.x, hand.z) > -Infinity) continue;
			hand.y = ground(hand) + 1.5;
			const flown = new Flown(KITES[flights % KITES.length], look);
			const { line, tails } = flown as unknown as { line: Vector3[]; tails: { of: Vector3[] }[] };
			const wind = { x: 2.5 * Math.cos((blows * Math.PI) / 2), y: 2.5 * Math.sin((blows * Math.PI) / 2) };
			for (let t = 0; t < 15; t += 1 / 30) {
				const was = flown.at.clone();
				flown.update(1 / 30, t, hand, wind, ground(flown.at), hand, false, top);
				if (t) jumps = Math.max(jumps, flown.at.distanceTo(was));
			}
			flights++;
			expect(flown.at.distanceTo(hand)).toBeGreaterThan(12);
			for (const p of tails.flatMap((x) => x.of)) expect(p.y).toBeGreaterThan(top(p.x, p.z));
			const p = new Vector3();
			const deep = Math.max(...line.slice(1).flatMap((to, k) => [0, 0.25, 0.5, 0.75, 1].map((f) => (Math.hypot(p.lerpVectors(line[k], to, f).x - hand.x, p.z - hand.z) < BESIDE ? 0 : top(p.x, p.z) - p.y))));
			if (deep > 0.3) through.push(`${side} ${blows} ${KITES[(flights - 1) % 3]} ${deep.toFixed(1)}`);
		}
		expect(flights).toBeGreaterThan(3);
		expect(through).toEqual([]);
		expect(jumps, 'metres in a thirtieth of a second').toBeLessThan(0.61);
	});
});
