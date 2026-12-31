import { describe, expect, it } from 'vitest';
import { BLOCK, CELL, type Spot } from './dungeon';
import { before, out, route } from './fixture';
import { block } from './layout';
import { APART } from './stairs';
import { Warren } from './warren';

const PLACES = Array.from({ length: 480 }, (_, i) => [i % 40, [0, 1, 3][i % 3] * APART + (Math.floor(i / 40) % 5) - 2, (Math.floor(i / 120) % 4) - 2] as const);
const all = PLACES.flatMap(([seed, bx, bz]) => {
	const made = block(seed, bx, bz);
	const gate = made.fixtures?.find((f) => f.id.endsWith('f:hoard'));
	return gate ? [{ seed, bx, bz, made, gate, by: made.fixtures!.find((f) => f.works?.includes(gate.id))! }] : [];
});
const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);

describe('a barred hoard', () => {
	it('is found now and then, some raised by a lever and some by a winch, and never in a cave or where one starts', () => {
		expect(all.length / PLACES.length).toBeGreaterThan(0.08);
		expect(all.length / PLACES.length).toBeLessThan(0.6);
		const wound = all.filter(({ by }) => by.kind === 'winch').length / all.length;
		expect(wound).toBeGreaterThan(0.1);
		expect(wound).toBeLessThan(0.6);
		for (let seed = 0; seed < 30; seed++) for (const bx of [0, APART * 2 + 1]) expect((block(seed, bx, 0).fixtures ?? []).filter((f) => f.id.includes('hoard'))).toEqual([]);
	});

	it('keeps from whoever is before it a rich chest and nothing else, and what raises it can be walked to', () => {
		for (const { seed, bx, bz, made, gate, by } of all) {
			const key = (p: Spot) => (Math.floor(p.z / CELL) - bz * BLOCK) * BLOCK + Math.floor(p.x / CELL) - bx * BLOCK;
			const shut = new Set([...made.fixtures!.filter((f) => f.kind === 'gate'), ...made.props.filter((p) => p.kind === 'wall')].map(key));
			const fill = (from: Spot) => {
				const seen = new Set([key(from)]);
				for (const c of seen)
					for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
						const [x, z] = [(c % BLOCK) + dx, Math.floor(c / BLOCK) + dz];
						if (x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && made.open[z * BLOCK + x] && !shut.has(z * BLOCK + x)) seen.add(z * BLOCK + x);
					}
				return seen;
			};
			const o = out(gate);
			const [within, without] = [-CELL, CELL].map((d) => fill({ x: gate.x + o.x * d, z: gate.z + o.z * d }));
			expect(within.size, `${seed} ${bx},${bz}`).toBe(1);
			const things = made.props.filter((p) => within.has(key(p)));
			expect(things.filter((p) => p.kind === 'chest' && p.rich)).toHaveLength(1);
			const w = out(by);
			expect(without.has(key({ x: by.x + w.x * 0.8, z: by.z + w.z * 0.8 })), `${seed} ${bx},${bz}`).toBe(true);
			expect(far(by, gate)).toBeLessThan(10);
		}
	});

	it('has a chain that goes through open air under a plain ceiling, from a clear stretch of solid wall', () => {
		for (const { seed, made, gate, by } of all) {
			const warren = new Warren(seed);
			const open = (p: Spot) => warren.open(Math.floor(p.x / CELL), Math.floor(p.z / CELL));
			const w = out(by);
			expect(open({ x: by.x - w.x * 0.3, z: by.z - w.z * 0.3 })).toBe(false);
			const spots = route(by, gate);
			spots.slice(1).forEach((to, i) => {
				for (let t = 0; t <= 1; t += 0.05) {
					const p = { x: spots[i].x + (to.x - spots[i].x) * t, z: spots[i].z + (to.z - spots[i].z) * t };
					expect(open(p)).toBe(true);
					expect(warren.high(Math.floor(p.x / CELL), Math.floor(p.z / CELL))).toBeLessThan(3.5);
				}
			});
			for (const p of made.props) if (before(by, p) > 0 && before(by, p) < 0.5 && !['rope', 'stool'].includes(p.kind)) expect(far(p, by), p.kind).toBeGreaterThan(0.7);
		}
	});
});
