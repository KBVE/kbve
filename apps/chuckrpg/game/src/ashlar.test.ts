import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { without, within, OUT } from './arch';
import { ashlar, LIES } from './ashlar';
import { OPEN } from './doorway';
import { Builder, Tile, TILES } from './room';

const all = (g: ReturnType<typeof within>, name: string) => {
	const a = g.getAttribute(name);
	return Array.from({ length: a.count }, (_, i) => new Vector3(a.getX(i), a.getY(i), a.itemSize > 2 ? a.getZ(i) : 0));
};

describe('a cut stone', () => {
	const build = (capped: boolean) => {
		const b = new Builder();
		ashlar(b, new Vector3(-1.4, 0, -1), new Vector3(1.4, 3, 0.5), Tile.rock, { at: 0.3, way: -1 }, { at: 1, way: 1 }, capped);
		return b.build();
	};

	it('has grain as large on every side, and turned outward', () => {
		for (const capped of [true, false]) {
			const g = build(capped);
			const [at, n, along, rise, index] = [all(g, 'position'), all(g, 'normal'), all(g, 'aAlong'), all(g, 'aRise'), g.index!.array];
			for (const [i, p] of at.entries()) {
				const flat = Math.max(...n[i].toArray().map(Math.abs)) > 0.999;
				if (flat) expect([along[i].length(), rise[i].length()]).toEqual([expect.closeTo(LIES, 5), expect.closeTo(LIES, 5)]);
				expect(Math.abs(along[i].dot(n[i])) + Math.abs(rise[i].dot(n[i]))).toBeLessThan(1e-5);
				expect(p.clone().sub(new Vector3(0, 1.5, -0.25)).dot(n[i])).toBeGreaterThan(0);
			}
			for (let t = 0; t < index.length; t += 3) {
				const [a, b, c] = [0, 1, 2].map((k) => at[index[t + k]]);
				expect(b.clone().sub(a).cross(c.clone().sub(a)).dot(n[index[t]])).toBeGreaterThan(0);
			}
		}
	});

	it('has no holes in it', () => {
		for (const capped of [true, false]) {
			const g = build(capped);
			const [at, index] = [all(g, 'position'), g.index!.array];
			const sum = new Vector3();
			for (let t = 0; t < index.length; t += 3) {
				const [a, b, c] = [0, 1, 2].map((k) => at[index[t + k]]);
				const area = b.clone().sub(a).cross(c.clone().sub(a)).divideScalar(2);
				sum.add(area);
			}
			// Only its back is left out, so what is seen of it is as large as that, whose corners are cut off as its ends are.
			expect(sum.x).toBeCloseTo(0, 5);
			expect(sum.y).toBeCloseTo(0, 5);
			expect(sum.z).toBeCloseTo(2.8 * 3 - (capped ? 2 * 0.03 ** 2 : 0), 5);
		}
	});
});

describe('the stones of a doorway', () => {
	it('have their grain go on from those of one side of it to those of the other', () => {
		const inside = (g: ReturnType<typeof within>, way: number) => {
			const [at, n, uv, along, rise] = ['position', 'normal', 'uv', 'aAlong', 'aRise'].map((k) => all(g, k));
			return (x: number, y: number, under: boolean) => {
				const p = new Vector3(x * way, y, OUT);
				const i = at.findIndex((q, k) => {
					if (under ? n[k].y > -0.99 || Math.abs(q.y - OPEN.h) > 1e-5 : Math.abs(n[k].x + Math.sign(p.x)) > 0.01 || Math.abs(q.x - p.x) > 1e-5) return false;
					const to = (d: Vector3, s: number) => s + p.clone().sub(q).dot(d) / d.lengthSq();
					const [u, v] = [to(along[k], uv[k].x * TILES - Tile.rock), to(rise[k], uv[k].y)];
					return u > 0 && u < 1 && v > 0 && v < 1;
				});
				expect(i).toBeGreaterThan(-1);
				const to = (d: Vector3) => p.clone().sub(at[i]).dot(d) / d.lengthSq();
				return [uv[i].x * TILES - Tile.rock + to(along[i]), uv[i].y + to(rise[i])];
			};
		};
		const [near, far] = [inside(without(), 1), inside(within(), -1)];
		for (const [x, y, under] of [[0.75, 0.5, false], [-0.75, 1.1, false], [0.4, OPEN.h, true], [-0.5, OPEN.h, true]] as const) {
			const [a, b] = [near(x, y, under), far(x, y, under)];
			expect(Math.abs(a[0] - b[0])).toBeLessThan(0.01);
			expect(Math.abs(a[1] - b[1])).toBeLessThan(0.01);
		}
	});
});
