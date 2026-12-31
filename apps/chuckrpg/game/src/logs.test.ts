import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BRANCHES, LOGS, branch, log, rounds } from './logs';
import { KINDS, bole } from './tree';
import { BARROWS, HAMLET, branches, footing, height, logged, logs, planted, road, shore, standing, stony } from './valley';

const HERE = { x: 0, z: 0 };
const all = logs(HERE, 260);

describe('what lies in the woods', () => {
	it('is there, more of it logs than stumps, off the road and clear of what is built and of the tarn', () => {
		expect(all.length).toBeGreaterThan(80);
		expect(all.length).toBeLessThan(1500);
		expect(new Set(all.map((t) => t.kind)).size).toBe(LOGS.length);
		for (const { x, z } of logged(HERE, 260)) {
			expect(Math.abs(x - road(z))).toBeGreaterThan(6);
			expect(shore(x, z)).toBeGreaterThan(0);
			for (const b of BARROWS) expect(Math.hypot(b.x - x, b.z - z)).toBeGreaterThan(12);
			for (const h of HAMLET) expect(Math.hypot(h.x - x, h.z - z)).toBeGreaterThan(8);
		}
	});

	it('is the same wherever whoever looks stands, and lies in no tree', () => {
		const near = (t: { x: number; z: number }) => Math.abs(t.x) < 100 && Math.abs(t.z) < 100;
		expect(logs({ x: 128, z: -64 }).filter(near)).toEqual(all.filter(near));
		const wide = KINDS.map(bole);
		const trees = planted(HERE).filter((t) => KINDS[t.kind].build !== 'bush');
		expect(logged(HERE, 200).filter((r) => trees.some((t) => Math.hypot(t.x - r.x, t.z - r.z) <= r.r + wide[t.kind] * t.size))).toEqual([]);
	});

	it('stops feet all along, as those who find their way are told', () => {
		const long = all.filter((t) => LOGS[t.kind - KINDS.length].long).slice(0, 40);
		for (const t of long) {
			const { long: much, wide } = LOGS[t.kind - KINDS.length];
			for (const share of [-0.42, -0.2, 0, 0.2, 0.42]) {
				const at = { x: t.x + Math.cos(t.yaw) * much * t.size * share, z: t.z - Math.sin(t.yaw) * much * t.size * share };
				const was = { ...at };
				expect(stony(at.x, at.z)).toBeLessThan(0);
				expect(standing(at).some((s) => Math.hypot(s.a.x - was.x, s.a.z - was.z) < s.r)).toBe(true);
				for (let i = 0; i < 12; i++) footing.collide(at, 0.3, height(at.x, at.z));
				expect(Math.hypot(at.x - was.x, at.z - was.z)).toBeGreaterThan(wide * 0.5);
			}
		}
	});

	it('crosses nothing that is built, no outcrop and no boulder', () => {
		const own = new Set(logged(HERE, 270).map((r) => `${r.x},${r.z}`));
		const met = logged(HERE, 260).filter((r) => standing(r).some(({ a, b, r: wide }) => {
			if (own.has(`${a.x},${a.z}`)) return false;
			const [dx, dz] = [b.x - a.x, b.z - a.z];
			const t = Math.min(1, Math.max(0, ((r.x - a.x) * dx + (r.z - a.z) * dz) / (dx * dx + dz * dz || 1)));
			return Math.hypot(a.x + dx * t - r.x, a.z + dz * t - r.z) < wide + r.r;
		}));
		expect(met).toEqual([]);
	});

	it('stops a shot that is low, and none that goes over it', () => {
		for (const t of all.slice(0, 40)) {
			const { long, high, wide } = LOGS[t.kind - KINDS.length];
			const top = (long ? wide * 1.6 : high) * t.size;
			const [dx, dz] = [Math.sin(t.yaw), Math.cos(t.yaw)];
			const shot = (over: number) => footing.struck!(new Vector3(t.x - dx, height(t.x, t.z) + over, t.z - dz), new Vector3(t.x + dx, height(t.x, t.z) + over, t.z + dz));
			const near = shot(top - 0.12);
			expect(near && Math.hypot(near.at.x - t.x, near.at.z - t.z)).toBeLessThan(1);
			const far = shot(top + 0.35);
			expect(far && far.normal.y === 0).toBeFalsy();
		}
	});

	it('lies across a slope that would roll it', () => {
		for (const t of all.filter((t) => LOGS[t.kind - KINDS.length].long)) {
			const n = { x: (height(t.x - 2, t.z) - height(t.x + 2, t.z)) / 4, z: (height(t.x, t.z - 2) - height(t.x, t.z + 2)) / 4 };
			const steep = Math.hypot(n.x, n.z);
			if (steep > 0.05) expect(Math.abs((Math.cos(t.yaw) * n.x - Math.sin(t.yaw) * n.z) / steep)).toBeLessThan(0.36);
		}
	});

	it('is whole, cheap, and within the rounds that stop feet', () => {
		for (const l of LOGS)
			for (const fine of [true, false]) {
				const { position, normal: faces, index, grain } = log(l, fine);
				expect(position.every(Number.isFinite) && faces.every(Number.isFinite)).toBe(true);
				expect(Math.max(...index)).toBeLessThan(position.length / 3);
				expect(index.length / 3).toBeLessThan(fine ? 420 : 100);
				expect(grain.some((v, i) => i % 3 === 1 && v > 1.5)).toBe(true);
				const ends = rounds(l).flatMap(({ off, r }) => [off - r, off + r]);
				const xs = position.filter((_, i) => i % 3 === 0);
				expect(Math.min(...ends)).toBeLessThan(Math.min(...xs) + 0.45);
				expect(Math.max(...ends)).toBeGreaterThan(Math.max(...xs) - 0.45);
			}
	});

	it('has branches among them that lie flat, under trees and off the road, and stop nobody', () => {
		const down = branches(HERE);
		expect(down.length).toBeGreaterThan(100);
		expect(down.length).toBeLessThan(1200);
		const stops = new Set(logged(HERE, 120).map((r) => `${r.x},${r.z}`));
		for (const t of down) {
			expect(BRANCHES[t.kind - KINDS.length - LOGS.length]).toBeDefined();
			expect(Math.abs(t.x - road(t.z))).toBeGreaterThan(4);
			expect(stops.has(`${t.x},${t.z}`)).toBe(false);
		}
		const near = (t: { x: number; z: number }) => Math.abs(t.x) < 20 && Math.abs(t.z) < 20;
		expect(branches({ x: 64, z: 0 }).filter(near)).toEqual(down.filter(near));
		for (const b of BRANCHES)
			for (const fine of [true, false]) {
				const { position, index } = branch(b, fine);
				expect(position.every(Number.isFinite)).toBe(true);
				expect(Math.max(...index)).toBeLessThan(position.length / 3);
				expect(index.length / 3).toBeLessThan(fine ? 200 : 60);
				const high = position.filter((_, i) => i % 3 === 1);
				expect(Math.min(...high)).toBeGreaterThan(-0.06);
				expect(Math.max(...high)).toBeLessThan(0.5);
			}
	});
});
