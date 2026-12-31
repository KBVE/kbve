import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { LINE, Tags, coffin } from './crypt';
import { BLOCK, CELL } from './dungeon';
import { FLOORS } from './floors';
import { Fray, type Fighter } from './fray';
import { block } from './layout';
import { APART, dug, stairs } from './stairs';
import { Walker } from './walker';
import { Warren } from './warren';

const CRYPT = APART * FLOORS.findIndex((f) => f.crypt);
const PLACES = Array.from({ length: 120 }, (_, i) => [i % 6, CRYPT + (i % 10) - 5, Math.floor(i / 10) - 6] as const);
const near = (a: { x: number; z: number }, b: { x: number; z: number }) => Math.hypot(a.x - b.x, a.z - b.z);

describe('the crypt', () => {
	const all = PLACES.map(([s, x, z]) => ({ at: [x, z], made: block(s, x, z) }));

	it('keeps the dead upright along its walls, and has their names strung across', () => {
		const sum = (n: (b: (typeof all)[number]['made']) => number) => all.reduce((t, { made }) => t + n(made), 0) / all.length;
		expect(sum((b) => b.props.filter((p) => p.kind === 'coffin').length)).toBeGreaterThan(5);
		expect(sum((b) => b.wires!.length)).toBeGreaterThan(0.6);
		expect(all.some(({ made }) => made.props.some((p) => p.kind === 'painting'))).toBe(false);
	});

	it('stands no coffin in another thing, and hides no torch', () => {
		for (const { made } of all)
			for (const p of made.props.filter((p) => p.kind === 'coffin')) {
				expect(made.props.every((q) => q === p || q.on || near(p, q) > 0.7)).toBe(true);
				expect(made.torches.every((t) => near(p, t) > 0.7)).toBe(true);
			}
	});

	it('always leaves a way round a line', () => {
		for (const { at: [bx, bz], made } of all)
			for (const { b, a } of made.wires!) {
				const far = near(a, b);
				const past = { x: b.x + ((b.x - a.x) / far) * 0.9, z: b.z + ((b.z - a.z) / far) * 0.9 };
				const [x, z] = [Math.floor(past.x / CELL) - bx * BLOCK, Math.floor(past.z / CELL) - bz * BLOCK];
				expect(made.open[z * BLOCK + x]).toBe(1);
				expect(made.props.every((p) => p.on || near(p, past) > 0.5)).toBe(true);
			}
	});

	it('has walls that give way by the stairs to the cave, and nowhere else', () => {
		const w = new Warren(3);
		const down = stairs(3, CRYPT, 0).find((s) => s.down)!;
		expect(Math.max(...[-1, 0, 1].map((i) => w.fails(down.x + i, down.z - 2)), w.fails(down.x, down.z - 1))).toBeGreaterThan(0.6);
		expect(w.fails(down.x, down.z - 12)).toBe(0);
		expect(w.fails(down.x - CRYPT * BLOCK, down.z - 1)).toBe(0);
	});

	it('has a way from the stairs down to it to the next ones, in one block', () => {
		for (let seed = 0; seed < 12; seed++) {
			const both = stairs(seed, CRYPT, 0);
			expect(both.map((s) => s.down).sort()).toEqual([false, true]);
			const cells = both.map((s) => new Set(dug(s).map(String)));
			expect([...cells[0]].some((c) => cells[1].has(c))).toBe(false);
			const w = new Warren(seed);
			const [from, to] = [both.find((s) => !s.down)!, both.find((s) => s.down)!];
			const seen = new Set([`${from.x + 2},${from.z - 1}`]);
			for (const c of seen) {
				const [x, z] = c.split(',').map(Number);
				for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) if (x + dx >= CRYPT * BLOCK && x + dx < (CRYPT + 1) * BLOCK && z + dz >= 0 && z + dz < BLOCK && w.open(x + dx, z + dz)) seen.add(`${x + dx},${z + dz}`);
			}
			expect(seen.has(`${to.x},${to.z - 1}`)).toBe(true);
			const me = new Walker((to.x + 0.5) * CELL, (to.z + 0.5) * CELL, w.footing);
			for (let i = 0; i < 200; i++) me.step(1 / 60, 0, 1);
			expect(me.y).toBeCloseTo(-3, 1);
		}
	});
});

describe('a line of name tags', () => {
	const wire = { id: '1,2,w0', a: { x: 0, z: 0 }, b: { x: 4, z: 0 }, stake: true };
	const heights = (t: Tags) => Array.from(t.geometry.getAttribute('position').array);

	it('is met where it is walked through, and not where it is walked round', () => {
		const t = new Tags(wire);
		expect(t.met({ x: 1, z: -0.1 }, { x: 1, z: 0.1 })).toBeCloseTo(1);
		expect(t.met({ x: 4.5, z: -0.1 }, { x: 4.5, z: 0.1 })).toBeNull();
		expect(t.met({ x: 1, z: 0.1 }, { x: 2, z: 0.1 })).toBeNull();
	});

	it('rattles from where it is struck to its ends, and then hangs as it did', () => {
		const t = new Tags(wire);
		const was = heights(t);
		const moved = () => heights(t).map((v, i) => (Math.abs(v - was[i]) > 1e-3 ? was[i - (i % 3)] : NaN)).filter((x) => !Number.isNaN(x));
		t.update(0.1);
		expect(moved()).toEqual([]);
		t.strike(0);
		t.update(0.15);
		expect(moved().length).toBeGreaterThan(0);
		expect(Math.max(...moved())).toBeLessThan(1.6);
		for (let i = 0; i < 20; i++) t.update(0.02);
		expect(Math.max(...moved())).toBeGreaterThan(3);
		for (let i = 0; i < 300; i++) t.update(0.02);
		expect(t.still).toBe(true);
		expect(moved()).toEqual([]);
	});

	it('hangs clear of the floor, and a coffin stands on it', () => {
		const t = new Tags({ ...wire, stake: false });
		expect(Math.min(...heights(t).filter((_, i) => i % 3 === 1))).toBeGreaterThan(LINE.y - 0.5);
		const g = coffin().build();
		g.computeBoundingBox();
		expect(g.boundingBox!.min.y).toBeGreaterThanOrEqual(0);
		expect(g.boundingBox!.max.y).toBeCloseTo(2);
	});

	it('brings those who hear it to have a look, who then go back to waiting', () => {
		const body = { at: new Vector3(0, 0, 0), figure: { rotation: { y: 0 } }, hits: 0, by: null, armed: true, reach: 1, blows: 1, stopped: 0, walk(way: Vector3 | null, pace: number) { if (way) this.at.addScaledVector(way, pace / 60); }, face() {}, raise() {} };
		const fray = new Fray(() => 'foe', { sees: () => false, way: (_, __, a, b) => new Vector3(b.x - a.x, 0, b.z - a.z).normalize() });
		const far = { at: new Vector3(40, 0, 40), yaw: 0, dead: false };
		const run = (n: number) => { for (let i = 0; i < n; i++) fray.update(1 / 60, new Map<number, Fighter>([[1, body]]), far); };
		run(5);
		fray.rumour(new Vector3(20, 0, 0), 16);
		run(60);
		expect(body.at.x).toBe(0);
		fray.rumour(new Vector3(5, 0, 0), 16);
		run(60 * 5);
		expect(near(body.at, { x: 5, z: 0 })).toBeLessThan(1);
		const { x } = body.at;
		run(60 * 5);
		expect(body.at.x).toBe(x);
	});
});
