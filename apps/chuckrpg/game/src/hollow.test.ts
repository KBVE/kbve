import { MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Chambers } from './chambers';
import { BLOCK, CELL, SPAN } from './dungeon';
import { FLOORS } from './floors';
import { GIRTH } from './foe';
import { bed, inside, leads, LID, SHELF } from './hollow';
import { block } from './layout';
import { looker, round } from './look.fixture';
import { halled, hollow } from './modules';
import { APART, stairs } from './stairs';
import { Walker } from './walker';
import { Warren } from './warren';
import { Ways } from './ways';

const CAVE = APART * FLOORS.findIndex((f) => f.cave);
/** The cavern beside the first block of the cave. */
const beside = (seed: number) => [[0, -1], [1, 0], [0, 1], [-1, 0]].map(([x, z]) => [CAVE + x, z]).find(([x, z]) => hollow(seed, x, z))!;
const SEEDS = Array.from({ length: 60 }, (_, i) => i);
const middle = (x: number, z: number) => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });
const cells = (seed: number) => {
	const [bx, bz] = beside(seed);
	const made = block(seed, bx, bz);
	const all = [];
	for (let z = 0; z < BLOCK; z++) for (let x = 0; x < BLOCK; x++) if (inside(x, z) && made.open[z * BLOCK + x]) all.push({ x, z, i: z * BLOCK + x });
	return { bx, bz, made, all, ledges: made.ledges! };
};
/** A slope in a warren: the cell before it, its own and the one it leads up to. */
const ramp = (w: Warren) => {
	const { bx, bz, all, ledges } = cells(w.seed);
	const { x, z, i } = all.find(({ i }) => ledges.lean[i] && !ledges.lift[i])!;
	return { x: bx * BLOCK + x, z: bz * BLOCK + z, way: ledges.lean[i] };
};

describe('a cavern', () => {
	it('is across the first block of a cave from its hall, with a way to it, and on no other floor', () => {
		for (const seed of SEEDS) {
			const [bx, bz] = beside(seed);
			expect(halled(seed, bx, bz)).toBe(false);
			expect(stairs(seed, bx, bz)).toEqual([]);
			const [a, b] = [block(seed, CAVE, 0).open, block(seed, bx, bz).open];
			const own = bx - CAVE;
			let ways = 0;
			for (let k = 0; k < BLOCK; k++) {
				const [x, z, px, pz] = own ? [own > 0 ? 15 : 0, k, own > 0 ? 0 : 15, k] : [k, bz > 0 ? 15 : 0, k, bz > 0 ? 0 : 15];
				if (a[z * BLOCK + x] && b[pz * BLOCK + px]) ways++;
			}
			expect(ways).toBeGreaterThan(0);
			for (let x = -3; x < 4; x++) for (let z = -3; z < 4; z++) expect(hollow(seed, x, z) || hollow(seed, APART + x, z)).toBe(false);
		}
	});

	it('has shelves at two heights, all of which can be walked to, and rock that stands free', () => {
		let fins = 0;
		for (const seed of SEEDS) {
			const { all, ledges, made } = cells(seed);
			const heights = new Set(all.map(({ i }) => Math.round(ledges.lift[i] / SHELF)));
			expect([...heights].sort()).toEqual([0, 1, 2]);
			const open = new Set(all.map(({ i }) => i));
			const first = all.find(({ x, z }) => [[0, -1], [1, 0], [0, 1], [-1, 0]].some(([dx, dz]) => !inside(x + dx, z + dz) && made.open[(z + dz) * BLOCK + x + dx]))!;
			expect(ledges.lift[first.i]).toBe(0);
			const seen = new Set([first.i]);
			for (const i of seen)
				for (const [dx, dz] of [[0, -1], [1, 0], [0, 1], [-1, 0]]) {
					const to = i + dz * BLOCK + dx;
					if (open.has(to) && leads(ledges, i % BLOCK, Math.floor(i / BLOCK), dx, dz)) seen.add(to);
				}
			expect(seen.size).toBe(open.size);
			fins += 121 - open.size;
		}
		expect(fins / SEEDS.length).toBeGreaterThan(5);
	});

	it('has one fire, over its highest shelf, and something under that worth the climb', () => {
		for (const seed of SEEDS) {
			const { bx, bz, made, ledges } = cells(seed);
			const at = ({ x, z }: { x: number; z: number }) => [Math.floor(x / CELL) - bx * BLOCK, Math.floor(z / CELL) - bz * BLOCK] as const;
			const fires = made.torches.filter((t) => inside(...at(t)));
			expect(fires.length).toBe(1);
			expect(fires[0].hangs).toBe(true);
			const gift = made.props.find((p) => p.kind === 'chest' && p.y === ledges.lift[at(p)[1] * BLOCK + at(p)[0]] && p.y! > SHELF)!;
			expect(Math.hypot(gift.x - fires[0].x, gift.z - fires[0].z)).toBeLessThan(8);
			for (const f of made.foes) expect(made.open[at(f)[1] * BLOCK + at(f)[0]]).toBe(1);
		}
	});

	it('is walked up by its ramps, and its shelves are walls to whoever is below', () => {
		for (const seed of [1, 3, 8]) {
			const w = new Warren(seed);
			const { x, z, way } = ramp(w);
			const from = middle(x, z - way);
			const me = new Walker(from.x, from.z, w.footing);
			for (let i = 0; i < 100; i++) me.step(1 / 60, 0, way);
			expect(me.y).toBeCloseTo(SHELF);
			// Out over the edge beside the ramp, down to where it began, and no way back but round.
			const side = [-1, 1].find((s) => w.open(x + s, z) && !w.bed(x + s, z, (z + 0.5) * CELL) && w.open(x + s, z + way) && w.bed(x + s, z + way, (z + way + 0.5) * CELL));
			if (!side) continue;
			const low = middle(x + side, z);
			const other = new Walker(low.x, low.z, w.footing);
			for (let i = 0; i < 100; i++) other.step(1 / 60, 0, way);
			expect(other.y).toBeLessThanOrEqual(0);
			expect(Math.floor(other.z / CELL)).toBe(z);
			other.jump();
			for (let i = 0; i < 60; i++) other.step(1 / 60, 0, way);
			expect(other.y).toBeCloseTo(SHELF);
		}
	});

	it('is gone about in by its ramps by those who find their own way', () => {
		for (const seed of [1, 3, 8, 12]) {
			const w = new Warren(seed);
			const { x, z, way } = ramp(w);
			const [low, high] = [middle(x, z - way), middle(x, z + way)];
			const ways = new Ways(w);
			ways.update(1, low);
			const path = ways.find(low, high)!;
			expect(path).not.toBeNull();
			const heights = path.map((p) => w.bed(Math.floor(p.x / CELL), Math.floor(p.z / CELL), p.z));
			for (let i = 1; i < heights.length; i++) expect(Math.abs(heights[i] - heights[i - 1])).toBeLessThan(0.3);
			expect(heights[heights.length - 1]).toBeCloseTo(SHELF);
		}
	});

	it('stops what is thrown at the side of a shelf, and lets by what goes over it', () => {
		const w = new Warren(3);
		const { bx, bz, all, ledges } = cells(3);
		let met = 0;
		for (const { x, z, i } of all)
			for (const dx of [-1, 1]) {
				const to = i + dx;
				if (ledges.lean[i] || ledges.lean[to] || ledges.lift[i] || !ledges.lift[to] || !w.open(bx * BLOCK + x + dx, bz * BLOCK + z)) continue;
				const p = middle(bx * BLOCK + x, bz * BLOCK + z);
				const hit = (y: number) => w.footing.struck(new Vector3(p.x, y, p.z), new Vector3(p.x + dx * CELL, y, p.z));
				expect(hit(0.5)!.normal.x).toBe(-dx);
				const over = hit(ledges.lift[to] + 0.4);
				expect(!over || !!over.of).toBe(true);
				met++;
			}
		expect(met).toBeGreaterThan(1);
	});

	it('keeps someone who lands on a shelf on it, and drops on the floor under them', () => {
		const w = new Warren(3);
		const { bx, bz, all, ledges } = cells(3);
		const { x, z, i } = all.find(({ i }) => ledges.lift[i] > SHELF && !ledges.lean[i])!;
		const p = middle(bx * BLOCK + x, bz * BLOCK + z);
		expect(w.footing.ground(p, GIRTH, 0)).toBeGreaterThanOrEqual(ledges.lift[i]);
		const on = new Vector3(p.x, ledges.lift[i], p.z);
		w.footing.collide(on, 0.1, on.y);
		expect(Math.hypot(on.x - p.x, on.z - p.z)).toBeLessThan(1);
		expect(bed(ledges, i, 0.5)).toBe(ledges.lift[i]);
	});

	it('is closed all round, with no gap where shelves, ramps and walls meet', () => {
		for (const seed of [3, 5]) {
			const w = new Warren(seed);
			const { bx, bz, all } = cells(seed);
			const c = new Chambers(w, new MeshBasicMaterial(), new MeshBasicMaterial());
			const at = { x: (bx + 0.5) * SPAN, z: (bz + 0.5) * SPAN };
			c.update(at, Infinity);
			const look = looker(c.group.children, at, 34);
			let [looks, off] = [0, 0];
			for (const { x, z } of all.filter((_, n) => n % 4 === 0)) {
				const p = middle(bx * BLOCK + x, bz * BLOCK + z);
				const eye = new Vector3(p.x, w.footing.ground(p, 0, 0) + 1.5, p.z);
				for (const way of round(40)) {
					const face = w.footing.struck(eye, eye.clone().addScaledVector(way, 12));
					if (!face || face.of) continue;
					looks++;
					const far = look(eye, way);
					expect(far).toBeLessThan(40);
					if (Math.abs(far - face.at.distanceTo(eye)) > 0.6) off++;
				}
			}
			expect(looks).toBeGreaterThan(600);
			// What skims a pool is stopped by its bed, and seen on its surface.
			expect(off / looks).toBeLessThan(0.1);
		}
	});

	it('has a ceiling far over its floor, and none of it is out in the passages', () => {
		const w = new Warren(3);
		const { bx, bz, all } = cells(3);
		for (const { x, z } of all) expect(w.lid(bx * BLOCK + x, bz * BLOCK + z)).toBe(LID);
		expect(w.hollow(middle(CAVE * BLOCK + 8, 8))).toBe(false);
	});
});
