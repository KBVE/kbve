import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { Builder, HALF, SOLIDS, Tile, collide, relief, room, sunk } from './room';

describe('the room', () => {
	it('keeps a walker inside the walls and out of every solid', () => {
		const r = 0.3;
		for (let heading = 0; heading < 360; heading++) {
			const at = { x: 0, z: 1.2 };
			for (let i = 0; i < 400; i++) {
				// Straight out for a while, then pushing round whatever it met.
				const a = ((heading + Math.max(0, i - 200)) * Math.PI) / 180;
				at.x += Math.cos(a) * 0.06;
				at.z += Math.sin(a) * 0.06;
				collide(at, r);
				expect(Math.max(Math.abs(at.x), Math.abs(at.z))).toBeLessThanOrEqual(HALF - r + 1e-9);
				const inside = SOLIDS.some((s) => Math.abs(at.x - s.x) < s.w / 2 + r - 1e-6 && Math.abs(at.z - s.z) < s.d / 2 + r - 1e-6);
				expect(inside).toBe(false);
			}
		}
	});

	it('is small enough for one cheap draw', () => {
		expect(room().index!.count / 3).toBeLessThan(2500);
	});
});

/** Photographs that are deeper the further right, and the further up. */
const height = Uint8Array.from({ length: 1536 * 256 }, (_, i) => 255 - ((i % 256) >> 1) - (Math.floor(i / 1536) >> 2));
const stones = { picture: null as never, books: null as never, height };

describe('the relief', () => {
	it('is never deeper than it says, and never stands out of the face', () => {
		const { deepest } = relief(stones);
		for (const tile of Object.values(Tile)) {
			let [least, most] = [Infinity, -Infinity];
			for (let y = 0; y < 256; y++)
				for (let x = 0; x < 256; x++) {
					const deep = sunk(tile, x, y, height);
					[least, most] = [Math.min(least, deep), Math.max(most, deep)];
				}
			expect(least).toBeGreaterThanOrEqual(0);
			expect(most).toBeLessThanOrEqual(deepest);
		}
	});

	it('is laid out as the picture is, from the bottom up', () => {
		const { map, deepest } = relief(stones);
		const { data, width: wide } = map.image as { data: Uint8Array; width: number };
		// The top of the picture is in the last row.
		expect(data[255 * wide + 256 + 20]).toBe(Math.round((sunk(Tile.brick, 20, 0, height) / deepest) * 255));
		expect(data[256 + 20]).toBe(Math.round((sunk(Tile.brick, 20, 255, height) / deepest) * 255));
	});

	it('knows how far a tile runs on a wall that is cut into cells', () => {
		const g = new Builder().quad(new Vector3(), new Vector3(2.4, 0, 0), new Vector3(0, 3.4, 0), Tile.brick).build();
		expect(g.getAttribute('aAlong').getX(0)).toBeCloseTo(4.8);
		expect(g.getAttribute('aRise').getY(0)).toBeCloseTo((3.4 / 3) * 4);
	});
});
