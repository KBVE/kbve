import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { block } from './layout';
import { APART } from './stairs';
import { Warren } from './warren';

const CAVE = 2 * APART;
const near = [-2, -1, 0, 1, 2];
const all = [1, 3, 7].flatMap((seed) => {
	const w = new Warren(seed);
	return near.flatMap((x) => near.map((z) => ({ w, seed, bx: CAVE + x, bz: z, made: w.block(CAVE + x, z) })));
});

describe('ore in the caves', () => {
	it('is there, of every kind but what lies in the valley alone, and nowhere that was built', () => {
		const veins = all.flatMap(({ made }) => made.veins ?? []);
		expect(veins.length).toBeGreaterThan(all.length * 0.4);
		expect(new Set(veins.map((v) => v.ore))).toEqual(new Set(['gather-coal', 'gather-iron-ore', 'gather-cobalt-ore', 'gather-adamantine-ore', 'gather-crystal-ore']));
		for (const level of [0, 1, 3]) for (const x of [0, 1, 2]) expect(block(3, level * APART + x, 1).veins).toBeUndefined();
	});

	it('is the same however often it is laid out, and named by its block, as marks are kept', () => {
		for (const { seed, bx, bz, made } of all.slice(0, 20)) expect(block(seed, bx, bz).veins).toEqual(made.veins);
		for (const { bx, bz, made } of all) for (const v of made.veins ?? []) expect(v.id).toMatch(new RegExp(`^${bx},${bz},vein \\d+$`));
	});

	it('can be stood before, on dry and level floor, and stops whoever walks into it', () => {
		for (const { w, made } of all)
			for (const v of made.veins ?? []) {
				const [ox, oz] = [Math.sin(v.yaw), Math.cos(v.yaw)];
				const at = (out: number) => ({ x: v.x + ox * (v.d / 2 + out), z: v.z + oz * (v.d / 2 + out) });
				for (const out of [0.5, 1]) {
					const stand = at(out);
					const was = { ...stand };
					w.footing.collide(stand, 0.3, v.foot);
					expect(Math.hypot(stand.x - was.x, stand.z - was.z)).toBeLessThan(0.01);
					expect(w.footing.ground(stand, 0.3, v.foot)).toBeCloseTo(v.foot, 1);
				}
				const within = at(-0.1);
				w.footing.collide(within, 0.3, v.foot);
				expect((within.x - v.x) * ox + (within.z - v.z) * oz).toBeGreaterThan(v.d / 2 + 0.15);
				expect(w.wade(at(0.5))).toBe(0);
				const behind = at(-v.d);
				expect(w.open(Math.floor(behind.x / CELL), Math.floor(behind.z / CELL))).toBe(false);
			}
	});

	it('is worked out for all once one marks it so, and whole again when that is forgotten', () => {
		const { w, made } = all.find(({ made }) => made.veins?.length)!;
		const [v] = made.veins!;
		const tall = () => w.juts(v).hi.y - v.foot;
		const was = tall();
		w.worked.add(v.id);
		const told = w.marks();
		expect(told).toEqual([{ kind: 'worked', id: v.id, value: 1 }]);
		expect(tall()).toBeLessThan(was);
		const other = new Warren(w.seed);
		for (const m of told) other.mark(m);
		expect(other.worked.has(v.id)).toBe(true);
		other.mark({ ...told[0], value: 0 });
		expect(other.worked.has(v.id)).toBe(false);
		w.worked.clear();
	});
});
