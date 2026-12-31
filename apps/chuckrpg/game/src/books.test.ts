import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { TOMES, block } from './books';
import { TILE, TILES, Tile } from './room';
import { BOOKS } from './joinery';
import { PROPS } from './props';

const spans = ({ tome: { w, t, h }, at }: (typeof BOOKS)[number][number]) => {
	const all = [0, w].flatMap((x) => [0, t].flatMap((y) => [0, h].map((z) => new Vector3(x, y, z).applyMatrix4(at))));
	const of = (k: 'x' | 'y' | 'z') => [Math.min(...all.map((p) => p[k])), Math.max(...all.map((p) => p[k]))];
	return { x: of('x'), y: of('y'), z: of('z') };
};

describe('the books', () => {
	it('are cut from places on their tile that do not run into each other', () => {
		for (const { spine: [x, y, w, h] } of TOMES) expect(x + w <= TILE && y + h <= TILE).toBe(true);
		for (const a of TOMES) for (const b of TOMES) if (a !== b && a.spine[1] === b.spine[1]) expect(a.spine[0] + a.spine[2] <= b.spine[0] || b.spine[0] + b.spine[2] <= a.spine[0]).toBe(true);
		for (const tome of TOMES) {
			const uv = block(tome).shape.getAttribute('uv');
			for (let i = 0; i < uv.count; i++) expect(Math.floor(uv.getX(i) * TILES)).toBe(Tile.book);
		}
	});

	it('stand, lean or lie on a board, under the next, clear of the candle, and no two in one place', () => {
		const { w, long = w } = PROPS.shelf;
		for (const books of BOOKS) {
			expect(books.length).toBeGreaterThan(40);
			const all = books.map((b) => ({ ...spans(b), leans: Math.abs(b.at.elements[8]) > 0.01 && Math.abs(b.at.elements[8]) < 0.9 }));
			for (const { x, y, z } of all) {
				const under = [0.12, 0.6, 1.08, 1.56].filter((k) => k <= y[0] + 1e-6).pop()!;
				expect(y[1]).toBeLessThan(under + 0.44);
				expect(x[0] > 0.05 - long / 2 && x[1] < long / 2 - 0.05).toBe(true);
				expect(z[0] > -w / 2 && z[1] < w / 2).toBe(true);
				if (under === 1.08) expect(x[1] < 0.16 || x[0] > 0.36).toBe(true);
			}
			for (const [i, a] of all.entries()) for (const b of all.slice(i + 1)) if (!a.leans && !b.leans) expect(Math.min(a.x[1], b.x[1]) - Math.max(a.x[0], b.x[0]) < 1e-6 || Math.min(a.y[1], b.y[1]) - Math.max(a.y[0], b.y[0]) < 1e-6).toBe(true);
		}
	});
});
