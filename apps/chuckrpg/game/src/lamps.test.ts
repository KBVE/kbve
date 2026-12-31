import { Vector4 } from 'three';
import { describe, expect, it } from 'vitest';
import { BURNS, about } from './lamps';
import { LEFT } from './hamlet';
import { HEARTHS } from './psx';
import { HAMLET, fires } from './valley';

const room = (n = HEARTHS) => Array.from({ length: n }, () => new Vector4());
/** A village of `n` lamps, 20 m apart along a road. */
const village = (x: number, n = 16) => Array.from({ length: n }, (_, i) => ({ x, y: 2, z: (i - n / 2) * 20 }));

describe('the fires about a place', () => {
	it('are all of those near it, burning in full', () => {
		for (const { x, z } of HAMLET) {
			const into = room();
			const lit = into.slice(0, about({ x, z }, into, 9.5));
			for (const f of fires().filter((f) => Math.hypot(f.x - x, f.z - z) < BURNS)) expect(lit.some((l) => l.x === f.x && l.z === f.z && l.w === 9.5)).toBe(true);
		}
	});
	it('are no more however many villages there are', () => {
		const into = room();
		const one = about({ x: 0, z: 0 }, into, 9.5, village(0));
		expect(about({ x: 0, z: 0 }, into, 9.5, Array.from({ length: 40 }, (_, i) => village(i * (BURNS + 40))).flat())).toBe(one);
		expect(about({ x: BURNS + 40, z: 0 }, into, 9.5, [...village(0), ...village(2 * (BURNS + 40))])).toBe(0);
	});
	it('are the nearest where there is no room for all', () => {
		const into = room(3);
		expect(about({ x: 0, z: 0 }, into, 9.5, village(0))).toBe(3);
		expect(into.map((l) => Math.abs(l.z)).sort((a, b) => a - b)).toEqual([0, 20, 20]);
	});
	it('go out bit by bit as they are left', () => {
		const into = room(1);
		let was = 9.5;
		for (let x = 0; x < BURNS + 40; x += 0.5) {
			const now = about({ x, z: 0 }, into, 9.5, [{ x: 0, y: 2, z: 0 }]) ? into[0].w : 0;
			expect(was - now).toBeGreaterThanOrEqual(0);
			expect(was - now).toBeLessThan(0.2);
			was = now;
		}
		expect(was).toBe(0);
	});
	it('burn in full for as long as any house they light is drawn', () => {
		let most = 0;
		for (const { x, z, block } of HAMLET) {
			const [c, n] = [Math.cos(block.yaw), Math.sin(block.yaw)];
			for (const f of fires()) {
				const [dx, dz] = [f.x - block.x, f.z - block.z];
				const [u, v] = [Math.max(0, Math.abs(dx * c - dz * n) - block.w / 2), Math.max(0, Math.abs(dx * n + dz * c) - block.d / 2)];
				if (Math.hypot(u, v) < 9.5) most = Math.max(most, Math.hypot(f.x - x, f.z - z));
			}
		}
		expect(most).toBeGreaterThan(5);
		expect(BURNS).toBeGreaterThanOrEqual(LEFT + most);
	});
});
