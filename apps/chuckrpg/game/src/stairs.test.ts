import { MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { looker, round } from './look.fixture';
import { HIGH } from './room';
import { APART, FALL, crossing, dug, levelOf, stairAt, stairs, type Stair } from './stairs';
import { Walker } from './walker';
import { Ways } from './ways';
import { CELL, BLOCK, SPAN } from './dungeon';
import { Chambers } from './chambers';
import { PEACE } from './modules';
import { block } from './layout';
import { gate } from './plan';
import { Warren } from './warren';

const SEEDS = Array.from({ length: 60 }, (_, i) => i * 7919 + 3);
const below = (s: Stair, seed: number) => stairs(seed, Math.floor(s.x / BLOCK) + APART, Math.floor(s.z / BLOCK)).find((o) => !o.down)!;
/** All stairs down from the first level near its start. */
const wells = (seed: number) => Array.from({ length: 49 }, (_, i) => stairs(seed, (i % 7) - 3, Math.floor(i / 7) - 3)).flat().filter((s) => s.down);
const [down] = stairs(3, 0, 0);
const middle = (x: number, z: number) => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });

/** Walks by places in turn, and across wherever the levels meet. */
function walk(seed: number, w: Walker, by: { x: number; z: number }[], each?: (w: Walker) => void): number {
	let crossed = 0;
	for (const to of by)
		for (let i = 0; i < 2000; i++) {
			// The same place in whichever level they are in by now.
			const x = to.x + levelOf(Math.floor(w.x / SPAN)) * APART * SPAN;
			const far = Math.hypot(x - w.x, to.z - w.z);
			if (far < 0.06) break;
			w.step(1 / 60, (x - w.x) / far, (to.z - w.z) / far);
			const over = crossing(seed, w);
			if (over) {
				[w.x, w.y] = [w.x + over.by.x, w.y + over.by.y];
				crossed++;
			}
			each?.(w);
		}
	return crossed;
}
const route = (s: Stair) => [middle(s.x, s.z - 1), middle(s.x, s.z + 3), middle(s.x + 2, s.z + 3), middle(s.x + 2, s.z - 1)];

describe('the stairs', () => {
	it('are many to a level and not all in the same place, but always in the first block, and at the same place in both levels', () => {
		const spots = new Set<string>();
		let sum = 0;
		for (const seed of SEEDS) {
			expect(stairs(seed, 0, 0).filter((s) => s.down)).toHaveLength(1);
			const all = wells(seed);
			// Another than the first is never far.
			expect(all.length).toBeGreaterThan(1);
			sum += all.length;
			for (const s of all) {
				const up = below(s, seed);
				expect([up.x - APART * BLOCK, up.z, up.from]).toEqual([s.x, s.z, s.from]);
				spots.add(`${s.x - Math.floor(s.x / BLOCK) * BLOCK},${s.z - Math.floor(s.z / BLOCK) * BLOCK}`);
			}
		}
		expect(spots.size).toBe(8);
		expect(sum / SEEDS.length).toBeGreaterThan(6);
	});

	it('can be walked to from all over their block, and open on nothing else', () => {
		for (const seed of SEEDS)
			for (const s of wells(seed).flatMap((s) => [s, below(s, seed)])) {
				const [bx, bz] = [Math.floor(s.x / BLOCK), Math.floor(s.z / BLOCK)];
				const { open, floor } = block(seed, bx, bz);
				const is = (x: number, z: number) => x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && open[z * BLOCK + x] === 1;
				const own = new Set(dug(s).map(([x, z]) => `${x - bx * BLOCK},${z - bz * BLOCK}`));
				const ways = dug(s).flatMap(([x, z]) => [[1, 0], [-1, 0], [0, 1], [0, -1]].map(([dx, dz]): [number, number] => [x - bx * BLOCK + dx, z - bz * BLOCK + dz])).filter(([x, z]) => is(x, z) && !own.has(`${x},${z}`));
				expect(ways).toEqual([[(s.down ? s.x : s.x + 2) - bx * BLOCK, s.z - bz * BLOCK - 1]]);
				const seen = new Set([`${ways[0]}`]);
				for (const c of seen) {
					const [x, z] = c.split(',').map(Number);
					for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) if (is(x + dx, z + dz)) seen.add(`${x + dx},${z + dz}`);
				}
				expect(floor.every((f) => seen.has(`${Math.floor(f.x / CELL) - bx * BLOCK},${Math.floor(f.z / CELL) - bz * BLOCK}`))).toBe(true);
			}
	});

	it('leave whoever comes down in peace, and nothing on the steps', () => {
		for (const seed of SEEDS)
			for (const s of wells(seed).map((s) => below(s, seed))) {
				const [bx, bz] = [Math.floor(s.x / BLOCK), Math.floor(s.z / BLOCK)];
				const at = middle(s.x + 2, s.z - 1);
				for (const [i, j] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]]) expect(block(seed, bx + i, bz + j).foes.every((f) => Math.hypot(f.x - at.x, f.z - at.z) >= PEACE)).toBe(true);
				const { foes, props, heaps } = block(seed, bx, bz);
				expect([...props, ...foes, ...heaps].some((p) => stairAt(seed, Math.floor(p.x / CELL), Math.floor(p.z / CELL)))).toBe(false);
			}
	});

	it('has no other way from level to level', () => {
		for (let bz = -40; bz < 40; bz++) expect(gate(7, APART / 2, bz, 'west')).toBe(-1);
	});

	it('is walked down and back up without a jolt or a fall', () => {
		const w = new Warren(3);
		for (const s of wells(3)) {
			const ROUTE = route(s);
			const me = new Walker(ROUTE[0].x, ROUTE[0].z, w.footing);
			let [y, level, jolt, air] = [0, 0, 0, 0];
			const watch = ({ x, y: now, grounded }: Walker) => {
				const at = levelOf(Math.floor(x / SPAN));
				if (at === level) jolt = Math.max(jolt, Math.abs(now - y));
				[y, level] = [now, at];
				if (!grounded) air++;
			};
			expect(walk(3, me, ROUTE, watch)).toBe(1);
			expect(me.y).toBeCloseTo(0, 6);
			expect(levelOf(Math.floor(me.x / SPAN))).toBe(1);
			expect(walk(3, me, [...ROUTE].reverse(), watch)).toBe(1);
			expect(me.y).toBeCloseTo(0, 6);
			expect(levelOf(Math.floor(me.x / SPAN))).toBe(0);
			expect(jolt).toBeLessThan(0.03);
			expect(air).toBe(0);
		}
	});

	it('can be jumped on under its own ceiling', () => {
		const at = middle(down.x + 1, down.z + 3);
		const me = new Walker(at.x - 0.5, at.z, new Warren(3).footing);
		[me.y, me.grounded] = [-FALL, true];
		me.jump();
		let top = -9;
		for (let i = 0; i < 120; i++) {
			me.step(1 / 60, 0, 0);
			top = Math.max(top, me.y);
		}
		expect(top).toBeGreaterThan(-FALL + 0.8);
		expect(me.y).toBeCloseTo(-FALL, 6);
	});

	it('looks the same from its turn in both levels', () => {
		for (const [seed, n] of [[3, 0], [3, 1], [11, 0], [11, 1]]) {
			const w = new Warren(seed);
			const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
			const s = wells(seed)[n];
			const turn = middle(s.x + 1, s.z + 3);
			const over = w.crossing({ x: turn.x + 0.06, z: turn.z })!.by;
			c.update(turn, Infinity, w.ready(turn));
			const [here, there] = [looker(c.group.children, turn, 9), looker(c.group.children, { x: turn.x + over.x, z: turn.z }, 9)];
			for (const z of [-0.8, 0, 0.8])
				for (const way of round(200)) {
					const eye = new Vector3(turn.x, -FALL + 1.62, turn.z + z);
					const [a, b] = [here(eye, way), there(eye.clone().add(over), way)];
					expect(a).toBeLessThan(30);
					expect(Math.abs(a - b)).toBeLessThan(0.02);
				}
		}
	});

	it('has walls without holes all the way, and stops what is thrown where they are drawn', () => {
		const w = new Warren(3);
		const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
		const at = middle(down.x, down.z);
		c.update(at, Infinity, w.ready(at));
		const look = looker(c.group.children, at, 14);
		let [far, n] = [0, 0];
		for (const [x, z] of dug(down)) {
			// The far end of the stub is never seen.
			if (w.bends(x, z) && z < down.z + 3) continue;
			const p = middle(x, z);
			const eye = new Vector3(p.x, w.footing.ground(p, 0.3, 0) + 1.6, p.z);
			for (const way of round(120)) {
				const face = w.footing.struck(eye, eye.clone().addScaledVector(way, 8));
				if (!face) continue;
				const off = look(eye, way);
				expect(off).toBeLessThan(9);
				if (Math.abs(face.at.distanceTo(eye) - off) > 0.6) far++;
				n++;
			}
		}
		expect(n).toBeGreaterThan(500);
		expect(far / n).toBeLessThan(0.03);
	});

	it('keeps those who live there from its turn, but not the player\u2019s company', () => {
		const w = new Warren(3);
		const ways = new Ways(w);
		const [top, turn] = [middle(down.x, down.z - 1), middle(down.x + 1, down.z + 3)];
		ways.update(1, top);
		expect(ways.find(top, turn)?.some((p) => w.bends(Math.floor(p.x / CELL), Math.floor(p.z / CELL))) ?? false).toBe(false);
		const way = ways.find(top, turn, true);
		expect(Math.hypot(way!.at(-1)!.x - turn.x, way!.at(-1)!.z - turn.z)).toBeLessThan(0.5);
	});

	it('is as high as any room all the way', () => {
		const { footing } = new Warren(3);
		for (const [x, z] of dug(down)) {
			const p = middle(x, z);
			expect(footing.roof!(p) - footing.ground(p, 0.3, 0)).toBeCloseTo(HIGH, 6);
		}
	});
});
