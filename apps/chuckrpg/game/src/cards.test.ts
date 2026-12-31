import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Cards, pictures, whirl } from './cards';

const still = new Vector3();
const WHITE = [1, 1, 1] as const;

describe('cards', () => {
	it('go when their time is up, whichever of them that is, and leave nothing to draw', () => {
		const cards = new Cards(8);
		cards.add('spark', new Vector3(1, 0, 0), still, 0.1, 0.1, WHITE);
		cards.add('rune', new Vector3(2, 0, 0), new Vector3(0, 1, 0), 1, 0.2, WHITE);
		cards.update(0.05);
		expect([cards.count, cards.mesh.visible]).toEqual([2, true]);
		cards.update(0.1);
		expect(cards.count).toBe(1);
		const at = cards.mesh.geometry.getAttribute('aAt');
		expect(at.getX(0)).toBe(2);
		expect(at.getY(0)).toBeCloseTo(0.15);
		cards.update(1);
		expect([cards.count, cards.mesh.visible]).toEqual([0, false]);
	});

	it('take no more than there is room for', () => {
		const cards = new Cards(3);
		for (let i = 0; i < 9; i++) cards.add('flame', still, still, 1, 0.1, WHITE);
		expect(cards.count).toBe(3);
	});

	it('fall, are held back by the air and grow as they were asked to', () => {
		const cards = new Cards(2);
		cards.add('smoke', still, new Vector3(1, 0, 0), 2, 0.5, WHITE, { falls: 10, drag: 2, grows: 3 });
		for (let i = 0; i < 10; i++) cards.update(0.1);
		const at = cards.mesh.geometry.getAttribute('aAt');
		expect(at.getX(0)).toBeLessThan(0.5);
		expect(at.getY(0)).toBeLessThan(-1);
		expect(at.getW(0)).toBeCloseTo(1);
	});

	it('are taken round and up by a whirl, and only within its reach', () => {
		const w = { at: new Vector3(), high: 3, foot: 0.6, top: 1.9, range: 3, spin: 7, lift: 2, grip: 5 };
		const goes = (x: number) => {
			const [p, v] = [new Float32Array([x, 1, 0]), new Float32Array(3)];
			whirl(w, p, v, 0, 0.1);
			return v;
		};
		expect(goes(1)[1]).toBeGreaterThan(0);
		expect(goes(1)[2]).toBeGreaterThan(0);
		expect([...goes(4)]).toEqual([0, 0, 0]);
	});

	it('have a picture for each kind, and for each of the 32 runes', () => {
		const px = pictures();
		const side = Math.sqrt(px.length / 2);
		const cell = side / 8;
		const covered = (column: number, row: number) => {
			let n = 0;
			for (let y = 0; y < cell; y++) for (let x = 0; x < cell; x++) if (px[((row * cell + y) * side + column * cell + x) * 2 + 1]) n++;
			return n;
		};
		for (let row = 0; row < 8; row++) for (let column = 0; column < 8; column++) expect(covered(column, row), `${column},${row}`).toBeGreaterThan(10);
	});
});
