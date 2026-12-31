import { describe, expect, it } from 'vitest';
import { KINDS, bloom, chances, nearest, sample, type Bed, type Bloom } from './flowers';

const flat = (side: number, value: number[]) => ({ side, data: Array.from({ length: side * side * 4 }, (_, i) => value[i % 4]) });
const bed: Bed = { murk: flat(4, [255, 255, 255, 255]), meadow: flat(4, [0, 0, 0, 0]), each: 0.42, fine: 128, edge: 125.6, near: { x: 0, z: 0 } };

const petalled = (f: Bloom | null) => !!f && KINDS[f.kind].heads.length > 0;
const over = (on: Bed) => Array.from({ length: 200 * 200 }, (_, i) => bloom(on, (i % 200) - 100, Math.floor(i / 200) - 100)).filter((f) => f !== null);

describe('flowers', () => {
	it('hashes a spot as the shader does, the same each time and different for each salt', () => {
		expect(chances(3, -7, 1)).toEqual(chances(3, -7, 1));
		expect(chances(3, -7, 1)).not.toEqual(chances(3, -7, 2));
		for (const n of chances(-300, 170, 2)) expect(n).toBeGreaterThanOrEqual(0), expect(n).toBeLessThanOrEqual(1);
	});

	it('reads a picture between its texels, and wraps it', () => {
		const p = { side: 2, data: [0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0] };
		expect(sample(p, 0.5, 0.25, 0)).toBeCloseTo(0.5, 5);
		expect(sample(p, 0.5 + 1, 0.25, 0)).toBeCloseTo(0.5, 5);
	});

	it('grows on as many spots as the shader says, on open good ground', () => {
		let n = 0;
		for (let x = 0; x < 60; x++) for (let z = 0; z < 60; z++) if (petalled(bloom(bed, x, z))) n++;
		expect(n / 3600).toBeGreaterThan(0.12);
		expect(n / 3600).toBeLessThan(0.19);
		expect(bloom({ ...bed, meadow: flat(4, [255, 0, 0, 0]) }, 1, 1)).toBeNull();
	});

	it('finds the nearest head near a point, as high as its kind stands', () => {
		const head = nearest(bed, 3, 3, 1.5)!;
		expect(Math.hypot(head.x - 3, head.z - 3)).toBeLessThan(1.5);
		expect(head.high).toBeGreaterThan(0.15);
		expect(head.high).toBeLessThan(1.1);
		expect(nearest({ ...bed, meadow: flat(4, [255, 0, 0, 0]) }, 3, 3, 1.5)).toBeNull();
	});

	it('grows in beds that are mostly of one kind, and of every kind over the land', () => {
		const all = over(bed).filter(petalled);
		const kinds = KINDS.filter((k) => k.heads.length);
		for (const [k, { name }] of kinds.entries()) expect(all.filter((f) => f.kind === k).length, name).toBeGreaterThan(all.length / kinds.length / 3);
		const alike = all.filter((f, i) => i && f.kind === all[i - 1].kind && Math.hypot(f.x - all[i - 1].x, f.z - all[i - 1].z) < 3).length;
		expect(alike / all.filter((f, i) => i && Math.hypot(f.x - all[i - 1].x, f.z - all[i - 1].z) < 3).length).toBeGreaterThan(0.5);
	});

	it('gives way under trees to ferns, other leafy plants and mushrooms, and to oats on rank ground', () => {
		const names = (on: Bed) => new Set(over(on).map((f) => KINDS[f.kind].name));
		const wood = names({ ...bed, murk: flat(4, [102, 102, 102, 255]), meadow: flat(4, [0, 0, 0, 230]) });
		expect([...wood].sort()).toEqual(['blueberry', 'broadleaf', 'fern', 'mushroom', 'nettle', 'shrub', 'strawberry', 'toadstool']);
		expect(names(bed)).not.toContain('oats');
		expect(names({ ...bed, meadow: flat(4, [0, 255, 0, 0]) })).toContain('oats');
	});

	it('has kinds that stand on the ground and are no larger than flowers, each with its heads on it', () => {
		for (const { name, dense, at, uv, index, heads } of KINDS) {
			const high = at.filter((_, i) => i % 3 === 1);
			expect(Math.min(...high), name).toBeGreaterThan(-40);
			expect(Math.min(...high), name).toBeLessThan(30);
			expect(Math.max(...high), name).toBeGreaterThan(heads.length ? 350 : 150);
			expect(Math.max(...high), name).toBeLessThan(950);
			expect(Math.max(...index), name).toBeLessThan(at.length / 3);
			expect(uv.length / 2, name).toBe(at.length / 3);
			expect(index.length / 3, name).toBeLessThan(dense ? 910 : 560);
			expect(heads.length, name).not.toBe(1);
			for (const [x, y, z] of heads) expect(Math.min(...Array.from({ length: at.length / 3 }, (_, i) => Math.hypot(at[i * 3] - x, at[i * 3 + 1] - y, at[i * 3 + 2] - z))), name).toBeLessThan(120);
		}
	});
});
