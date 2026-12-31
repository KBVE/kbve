import { MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BOTTLES, bottle } from './bottle';
import { Stubs } from './candle';
import { smithereens } from './parts';
import { PROPS } from './props';
import { Warren } from './warren';

describe('a bottle', () => {
	it('stands on its foot, and breaks into glass and a cork that fall and lie', () => {
		for (let which = 0; which < BOTTLES; which++) {
			const g = bottle(which);
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			expect(Math.abs(min.y)).toBeLessThan(0.001);
			expect(max.y).toBeLessThan(0.35);
			const all = smithereens(which);
			expect(all.length).toBeGreaterThan(5);
			for (const { shape, at, half } of all) {
				expect([...shape.getAttribute('position').array, ...half.toArray()].every(Number.isFinite)).toBe(true);
				expect(Math.min(...half.toArray())).toBeGreaterThan(0);
				expect(at.y > 0 && at.y < max.y).toBe(true);
			}
			const stubs = new Stubs({ collide: () => {}, ground: () => 0 }, new MeshBasicMaterial());
			stubs.scatter(all, new Vector3(0, 0.8, 0), new Vector3(0, 0, -1));
			for (let i = 0; i < 300; i++) stubs.update(1 / 60);
			expect(stubs.pieces.every((p) => p.state === 'lying' && p.at.y < 0.1)).toBe(true);
		}
	});

	it('stands on tables, shelves and crates, apart from what else is there, and falls with them', () => {
		const met: Record<string, number> = {};
		for (let seed = 0; seed < 30; seed++) {
			const w = new Warren(seed);
			const { props } = w.block(1, 1);
			for (const p of props.filter((q) => q.kind === 'bottle')) {
				const base = props.find((q) => q.id === p.on)!;
				met[base.kind] = (met[base.kind] ?? 0) + 1;
				expect(w.upon(base)).toContain(p);
				for (const q of w.upon(base)) if (q !== p && q.y === p.y) expect(Math.hypot(p.x - q.x, p.z - q.z)).toBeGreaterThan((PROPS[p.kind].w + PROPS[q.kind].w) / 2 + 0.02);
			}
		}
		expect(Object.keys(met).sort()).toEqual(['crate', 'shelf', 'table']);
	});
});
