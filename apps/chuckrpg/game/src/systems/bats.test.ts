import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { HIGH, LEG, Way } from '../bat';
import { CELL, SPAN, type Spot } from '../dungeon';
import { bars, before, type Fixture } from '../fixture';
import { AROUND } from '../modules';
import { onward } from '../onward';
import { BOWL } from '../props';
import { whole } from '../search';
import { APART } from '../stairs';
import { Warren } from '../warren';
import { barred, perch, stops } from './bats';

const cell = (v: number) => Math.floor(v / CELL);
const laid = (w: Warren, at: Spot) => {
	while (w.scout(at));
};

describe('the way bats show', () => {
	it.each([3, 7, 21, 99])('goes over open floor to stairs down in dungeon %i, on every level that has them', (seed) => {
		const w = new Warren(seed);
		for (const level of [0, 1, 2]) {
			const from = { x: w.start.x + level * APART * SPAN, z: w.start.z };
			laid(w, from);
			// The first block of a level always has stairs, and what is open there is not the same on each.
			let at = from;
			for (let i = 0; !w.open(cell(at.x), cell(at.z)) || w.stair(cell(at.x), cell(at.z)); i++) at = { x: from.x + (i % 12) * CELL, z: from.z - Math.floor(i / 12) * CELL };
			const spots = whole(onward(w, at));
			expect(spots, `level ${level}`).not.toBe(null);
			expect(spots!.every((p) => w.open(cell(p.x), cell(p.z)))).toBe(true);
			const end = spots!.at(-1)!;
			expect(w.stair(cell(end.x), cell(end.z))?.down).toBe(true);
			const way = new Way(spots!);
			for (let d = 0; d < way.long; d += 0.2) expect(w.open(cell(way.at(d).x), cell(way.at(d).z))).toBe(true);
		}
	});

	/** The way from the start, and a cell in the midst of it with the one before, where it goes straight on over an even floor. */
	const midst = (w: Warren) => {
		const spots = whole(onward(w, w.start))!;
		const i = spots.findIndex((p, k) => k > 2 && k < spots.length - 8 && !w.props(p, CELL).length && spots[k - 1].x + spots[k + 1].x === 2 * p.x && spots[k - 1].z + spots[k + 1].z === 2 * p.z);
		return { on: spots[i], from: spots[i - 1] };
	};
	const over = (spots: Spot[] | null, at: Spot) => !!spots?.some((p) => Math.hypot(p.x - at.x, p.z - at.z) < 0.1);
	const blockOf = (w: Warren, { x, z }: Spot) => w.block(Math.floor(x / SPAN), Math.floor(z / SPAN));

	it.each(['pillar', 'spire', 'taper', 'trunk', 'wall'] as const)('goes round a %s that stands in it', (kind) => {
		for (const seed of [3, 7, 21, 99]) {
			const w = new Warren(seed);
			laid(w, w.start);
			const { on } = midst(w);
			blockOf(w, on).props.push({ id: 'new', kind, ...on });
			expect(over(whole(onward(w, w.start)), on)).toBe(false);
		}
	});

	it('goes through no pillar and no spire, nor up the side of a shelf, on any level', () => {
		let shelves = 0;
		for (let seed = 1; seed <= 12; seed++) {
			const w = new Warren(seed);
			for (const level of [0, 1, 2]) {
				const from = { x: w.start.x + level * APART * SPAN, z: w.start.z };
				laid(w, from);
				for (const { bx, bz } of w.near(from, 30)) {
					shelves += +!!w.block(bx, bz).ledges;
					for (const m of w.block(bx, bz).floor.filter((_, i) => i % 7 === 0)) {
						if (w.stair(cell(m.x), cell(m.z))) continue;
						const spots = whole(onward(w, m)) ?? [];
						spots.forEach((p, i) => {
							// It may begin beside one.
							if (i) expect(w.props(p, 0.9).filter((q) => /pillar|spire|taper|trunk/.test(q.kind))).toEqual([]);
							const was = spots[i - 1];
							if (!was || w.stair(cell(p.x), cell(p.z))) return;
							const at = (k: number) => w.footing.ground(new Vector3(was.x + (p.x - was.x) * k, 0, was.z + (p.z - was.z) * k), 0, 0);
							for (let k = 0; k < 1; k += 0.1) expect(Math.abs(at(k + 0.1) - at(k)), 'no step').toBeLessThan(0.3);
						});
					}
				}
			}
		}
		expect(shelves).toBeGreaterThan(5);
	});

	it.each([3, 7, 21, 99])('goes through a shut gate only from the side of its bolt, and through any once it is up, in dungeon %i', (seed) => {
		const w = new Warren(seed);
		laid(w, w.start);
		const { on, from } = midst(w);
		const toward = AROUND.findIndex(([dx, dz]) => dx === Math.sign(from.x - on.x) && dz === Math.sign(from.z - on.z)) as Fixture['faces'];
		const gate: Fixture = { id: 'new', kind: 'gate', ...on, faces: toward, w: CELL, h: 2.5, bolted: true };
		(blockOf(w, on).fixtures ??= []).push(gate);
		expect(over(whole(onward(w, w.start)), on), 'its bolt is on this side').toBe(true);
		gate.faces = ((toward + 2) % 4) as Fixture['faces'];
		expect(over(whole(onward(w, w.start)), on), 'its bolt is beyond').toBe(false);
		[gate.faces, gate.bolted] = [toward, false];
		expect(over(whole(onward(w, w.start)), on), 'a lever raises it').toBe(false);
		w.worked.add(gate.id);
		expect(over(whole(onward(w, w.start)), on), 'it is up').toBe(true);
	});

	it('goes from beside a shut gate through it only from the side of its bolt', () => {
		const sides = [0, 0];
		for (let seed = 1; seed <= 12; seed++) {
			const w = new Warren(seed);
			laid(w, w.start);
			for (const f of w.fixtures(w.start, 40)) {
				if (f.kind !== 'gate' || f.solid) continue;
				const [dx, dz] = AROUND[f.faces];
				for (const side of [1, -1]) {
					const spots = whole(onward(w, { x: f.x + dx * side * 0.4, z: f.z + dz * side * 0.4 }));
					if (!spots || before(f, spots[1]) * side >= 0) continue;
					expect([f.bolted, side], f.id).toEqual([true, 1]);
					sides[0]++;
				}
				w.worked.add(f.id);
				const up = [1, -1].map((side) => whole(onward(w, { x: f.x + dx * side * 0.4, z: f.z + dz * side * 0.4 })));
				sides[1] += up.filter((spots, i) => spots && before(f, spots[1]) * (i ? -1 : 1) < 0).length;
				w.worked.delete(f.id);
			}
		}
		expect(Math.min(...sides)).toBeGreaterThan(3);
	});

	it('has them hang from nothing but the ceiling', () => {
		const hung = (what: object, z: number, lid: (x: number, z: number) => number = () => 3.4, yaw = 0) => {
			const { fixtures = [], ...rest } = what as { fixtures?: Fixture[] };
			const w = { fixtures: () => fixtures, stair: () => null, open: () => true, lid, near: () => [{ bx: 0, bz: 0 }], block: () => ({ arches: [], props: [], torches: [], ...rest }), footing: { ground: () => 0, roof: ({ x, z }: Spot) => lid(cell(x), cell(z)) } } as unknown as Warren;
			return perch(w, { x: 0, z, yaw });
		};
		expect(hung({}, 0)).toBe(true);
		// The first is under it, and the second so far off that they are down in time.
		for (const what of [
			{ fixtures: [{ id: 'g', kind: 'gate', x: 0, z: 0, faces: 0, h: 2.5 }] },
			{ props: [{ id: 'd', kind: 'door', x: 0, z: 0, turned: false }] },
			{ arches: [{ x: 0, z: 0, turned: false }] },
			{ torches: [{ x: 0, z: 0, y: BOWL.y, hangs: true }] },
		]) expect([0, 0.6, 2.4].map((z) => hung(what, z, 'arches' in what ? () => 4.8 : undefined)), JSON.stringify(what)).toEqual([false, false, true]);
		// A great hall's ceiling is higher than that of the passage it opens on.
		const high = (_: number, z: number) => (z > 0 ? 4.8 : 3.4);
		expect([CELL + 0.3, CELL * 2].map((z) => hung({}, z, high))).toEqual([false, true]);
		// Along the side of it there is room for one, and not for those beside that one.
		expect([0, Math.PI / 2].map((yaw) => hung({}, CELL + 1.65, high, yaw))).toEqual([true, false]);
	});

	it('lays out nothing that was not', () => {
		const w = new Warren(5);
		const had = w.held;
		whole(onward(w, w.start));
		expect(w.held).toBe(had);
	});

	it.each([0, 0.5, 0.6, 0.8, 1])('has them wait before a gate until its bars are over them, when it is %d up', (up) => {
		const gate: Fixture = { id: 'gate', kind: 'gate', x: 0, z: 5, faces: 0, w: CELL, h: 2.5 };
		const near = ({ x, z }: Spot, far: number) => (Math.hypot(x - gate.x, z - gate.z) < far ? [gate] : []);
		const w = { fixtures: near, props: () => [], moved: () => up, swung: () => 0, stair: () => null, open: () => true, lid: () => 3.4, near: () => [], footing: { ground: () => 0, roof: () => 3.4 } } as unknown as Warren;
		const way = new Way([{ x: 0, z: 0 }, { x: 0, z: 10 }]);
		const free = bars(gate, up).lo.y > HIGH + 0.2;
		expect(free).toBe(up === 1);
		expect(stops(w, way, 0, way.long) === way.long).toBe(free);
		for (const d of [4.5, 4.97]) expect(barred(w, way, d), `at ${d} m`).toBe(!free);
		expect(barred(w, way, 5.02), 'past it').toBe(false);
	});

	it.each([3, 7, 21, 99])('has them hang under a ceiling, before doors that are shut, and go on once those are open, in dungeon %i', (seed) => {
		const w = new Warren(seed);
		laid(w, w.start);
		const way = new Way(whole(onward(w, w.start))!);
		let at = 0;
		let opened = 0;
		for (let i = 0; i < 200 && at < way.long; i++) {
			const to = stops(w, way, at, Math.min(way.long, at + LEG));
			for (let d = at; d < to; d += 0.2) for (const p of w.props(way.at(d), CELL / 2)) if (p.kind === 'door') expect(w.swung(p), 'none is flown through shut').not.toBe(0);
			if (to < way.long && to > at) {
				const p = way.at(to);
				expect(w.footing.roof!(p) - w.footing.ground(new Vector3(p.x, 0, p.z), 0.01, 0)).toBeGreaterThan(HIGH);
			}
			if (to - at > 1.5) {
				at = to;
				continue;
			}
			const ahead = [1, 2, 3, 4, 5, 6].map((d) => way.at(at + d));
			const gate = ahead.flatMap((p) => w.fixtures(p, CELL / 2)).find((f) => f.kind === 'gate' && !w.moved(f));
			if (gate) {
				expect(before(gate, way.at(at)), 'its bolt is on this side').toBeGreaterThan(0);
				w.worked.add(gate.id);
				continue;
			}
			const shut = ahead.flatMap((p) => w.props(p, CELL / 2)).find((p) => p.kind === 'door' && !w.swung(p));
			expect(shut, `nothing shut at ${at.toFixed(1)} of ${way.long.toFixed(1)}`).toBeTruthy();
			w.push(shut!, way.at(at));
			opened++;
		}
		expect(at).toBe(way.long);
		expect(opened).toBeLessThan(20);
	});
});
