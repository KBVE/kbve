import { Mesh, MeshBasicMaterial, Quaternion, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Chambers } from './chambers';
import { CELL, SPAN } from './dungeon';
import { FLOORS } from './floors';
import { block } from './layout';
import { halled } from './modules';
import { PROPS } from './props';
import { GRAND } from './room';
import { APART, levelOf, stairs } from './stairs';
import { DIPPED, GREAT, HUNG, flame, grown, rack, taper, vat } from './tallow';
import { Walker } from './walker';
import { Warren } from './warren';

const WORKS = APART * FLOORS.findIndex((f) => f.works);
const all = Array.from({ length: 120 }, (_, i) => [i % 6, WORKS + (i % 10) - 5, Math.floor(i / 10) - 6] as const).map(([s, x, z]) => ({ s, x, z, made: block(s, x, z) }));
const near = (a: { x: number; z: number }, b: { x: number; z: number }) => Math.hypot(a.x - b.x, a.z - b.z);

describe('the tallow works', () => {
	it('are come down to from the cave', () => {
		expect(FLOORS[levelOf(WORKS) - 1].cave).toBe(true);
		for (let seed = 0; seed < 20; seed++) {
			const [down] = stairs(seed, WORKS - APART, 0).filter((s) => s.down);
			const [up] = stairs(seed, WORKS, 0);
			expect(up.down).toBe(false);
			expect([down.x + APART * 16, down.z]).toEqual([up.x, up.z]);
			const w = new Warren(seed);
			const me = new Walker((up.x + 2.5) * CELL, (up.z - 0.5) * CELL, w.footing);
			for (let i = 0; i < 200; i++) me.step(1 / 60, 0, 1);
			expect(me.y).toBeCloseTo(3, 1);
		}
	});

	it('are full of racks, vats and great candles, every one of them lit, and more so than other floors', () => {
		const sum = (n: (b: (typeof all)[number]['made']) => number) => all.reduce((t, { made }) => t + n(made), 0) / all.length;
		for (const kind of ['rack', 'vat', 'taper'] as const) expect(sum((b) => b.props.filter((p) => p.kind === kind).length)).toBeGreaterThan(1);
		for (const { made } of all) {
			const great = made.props.filter((p) => p.kind === 'taper' || p.kind === 'trunk');
			const wax = made.torches.filter((t) => t.wax);
			expect(wax.length).toBe(great.length);
			for (const p of great) expect(wax.some((t) => t.x === p.x && t.z === p.z && t.y === flame(p.kind as 'taper'))).toBe(true);
			expect(made.props.some((p) => p.kind === 'pillar' || p.kind === 'well')).toBe(false);
		}
		const above = all.reduce((n, { s, x, z }) => n + block(s, x - WORKS, z).torches.length, 0) / all.length;
		expect(sum((b) => b.torches.length)).toBeGreaterThan(above * 1.1);
	});

	it('have candles as large as trees in their halls, under the ceiling and clear of the hoard', () => {
		const halls = all.filter(({ made }) => made.hall);
		expect(halls.length).toBeGreaterThan(5);
		let most = 0;
		for (const { made } of halls) {
			const trees = made.props.filter((p) => p.kind === 'trunk');
			expect(trees.length).toBeGreaterThan(0);
			most += trees.length;
			for (const t of trees) for (const p of [...made.props, ...made.hall!.nests]) if (p !== t) expect(near(t, p)).toBeGreaterThan(1.2);
		}
		expect(most / halls.length).toBeGreaterThan(2);
		const y = flame('trunk');
		expect(y + 0.056 * 1.14 * grown(y)).toBeLessThan(GRAND);
	});

	it('stand nothing in anything else', () => {
		for (const { made } of all)
			for (const p of made.props.filter((p) => p.kind === 'rack' || p.kind === 'vat'))
				for (const q of made.props) if (q !== p && !q.on && q.kind !== 'door' && q.kind !== 'wall') expect(near(p, q)).toBeGreaterThan(0.75);
	});

	it('have every flame lean toward the same hall, whatever it stands on', () => {
		const w = new Warren(5);
		const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
		const at = { x: (WORKS + 0.5) * SPAN, z: 0.5 * SPAN };
		const to = w.draught(at.x)!;
		expect(halled(5, Math.floor(to.x / SPAN), Math.floor(to.z / SPAN))).toBe(true);
		expect(w.draught(0)).toBeNull();
		c.update(at, Infinity);
		let seen = 0;
		const leans: Mesh[] = [];
		c.flutter(0);
		c.group.updateMatrixWorld(true);
		c.group.traverse((o) => o instanceof Mesh && o.userData.leans && leans.push(o));
		for (const flame of leans) {
			const foot = flame.getWorldPosition(new Vector3());
			const up = new Vector3(0, 1, 0).applyQuaternion(flame.getWorldQuaternion(new Quaternion())).setY(0);
			const way = new Vector3(to.x - foot.x, 0, to.z - foot.z).normalize();
			if (up.dot(way) > 0.15) seen++;
		}
		expect(leans.length).toBeGreaterThan(8);
		expect(seen / leans.length).toBeGreaterThan(0.95);
	});

	it('have candles, vats and racks that are as large as what is bumped into', () => {
		for (const [made, kind, size] of [[taper(0), 'taper', GREAT], [vat(), 'vat', 1], [rack(), 'rack', 1]] as const) {
			const g = made.build();
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			const half = (PROPS[kind].long ?? PROPS[kind].w) / 2;
			expect(Math.max(max.x, -min.x) * size).toBeLessThan(half + 0.08);
			expect(Math.max(max.x, -min.x) * size).toBeGreaterThan(half * 0.8);
			expect((kind === 'taper' ? max.y - min.y : max.y) * size).toBeLessThan(PROPS[kind].h + 0.25);
		}
		expect(Math.min(...HUNG.map((h) => h.y)) - DIPPED.long).toBeGreaterThan(0.1);
	});
});
