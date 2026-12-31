import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { ART, HUNG, PAINTINGS, aged, painting, scaled } from './painting';
import { unframed } from './parts';
import { TILE, TILES, Tile } from './room';
import { PROPS } from './props';
import { Warren } from './warren';

describe('a painting', () => {
	it('lies on its tile apart from the others, and is darker for its age', () => {
		expect(ART.cell.w * ART.across).toBeLessThanOrEqual(TILE);
		expect(ART.cell.h * Math.ceil(PAINTINGS.length / ART.across)).toBeLessThanOrEqual(TILE);
		const white = aged(new Uint8ClampedArray(ART.w * ART.h * 4).fill(255), 1);
		const none = aged(null, 1);
		const mean = (of: Uint8ClampedArray) => of.reduce((a, c, i) => a + (i % 4 < 3 ? c : 0), 0) / (ART.w * ART.h * 3);
		expect(mean(white)).toBeLessThan(230);
		expect(mean(none)).toBeLessThan(mean(white) / 4);
	});

	it('is cheap, stands on its foot, and shows its own picture the right way up', () => {
		const seen = new Set<string>();
		for (let which = 0; which < HUNG; which++) {
			const g = painting(which);
			expect(g.index!.count / 3).toBeLessThan(40);
			g.computeBoundingBox();
			expect(g.boundingBox!.min.y).toBeCloseTo(0);
			expect(g.boundingBox!.max.y).toBeCloseTo(PROPS.painting.h * scaled(which));
			const [at, uv, normal] = ['position', 'uv', 'normal'].map((n) => g.getAttribute(n));
			const art = Array.from({ length: uv.count }, (_, i) => i).filter((i) => Math.floor(uv.getX(i) * TILES) === Tile.art);
			expect(art).toHaveLength(4);
			for (const i of art) for (const j of art) {
				if (at.getX(i) > at.getX(j) + 0.01) expect(uv.getX(i)).toBeGreaterThan(uv.getX(j));
				if (at.getY(i) > at.getY(j) + 0.01) expect(uv.getY(i)).toBeGreaterThan(uv.getY(j));
			}
			expect(normal.getZ(art[0])).toBeCloseTo(1);
			seen.add(art.map((i) => `${uv.getX(i).toFixed(4)},${uv.getY(i).toFixed(4)}`).join());
			for (const { shape, half } of unframed(which)) {
				expect(shape.getAttribute('position').count).toBeLessThanOrEqual(24);
				expect(shape.index!.count).toBeLessThanOrEqual(36);
				expect(Math.min(...half.toArray())).toBeGreaterThan(0);
			}
		}
		expect(seen.size).toBe(PAINTINGS.length);
	});

	it('hangs flat on a wall, clear of torches, doors and shelves, where a blade reaches it but nobody bumps into it', () => {
		const met = new Set<number>();
		for (let seed = 0; seed < 25; seed++) {
			const w = new Warren(seed);
			const { props } = w.block(1, 1);
			for (const p of props.filter((q) => q.kind === 'painting')) {
				met.add(p.which!);
				const cell = [p.x, p.z].map((v) => (Math.floor(v / CELL) + 0.5) * CELL);
				const out = new Vector3(cell[0] - p.x, 0, cell[1] - p.z);
				expect(Math.min(Math.abs(out.x), Math.abs(out.z))).toBeCloseTo(0);
				const wall = new Vector3(p.x, 0, p.z).addScaledVector(out.clone().normalize(), -0.1);
				expect(w.open(Math.floor(wall.x / CELL), Math.floor(wall.z / CELL))).toBe(false);
				for (const t of w.torches(p)) expect(Math.hypot(t.x - p.x, t.z - p.z)).toBeGreaterThan(0.7);
				for (const q of props) if (['shelf', 'door', 'altar', 'wall'].includes(q.kind)) expect(Math.hypot(q.x - p.x, q.z - p.z)).toBeGreaterThan(q.kind === 'wall' ? CELL / 2 + 0.1 : 0.9);
				const eye = new Vector3(cell[0], 1.62, cell[1]);
				expect(w.footing.struck(eye, new Vector3(p.x, 1.62, p.z).addScaledVector(out, -1))?.of).toBe(p);
				const me = { x: p.x, z: p.z };
				const without = { ...me };
				w.footing.collide(me, 0.3);
				expect(w.smash(p)).toBe(true);
				w.footing.collide(without, 0.3);
				expect(me).toEqual(without);
			}
		}
		expect(met.size).toBe(HUNG);
	});
});
