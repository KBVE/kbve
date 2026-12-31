import { PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { suffered, suffers } from './hurts';
import { NUMBERS, Tallies, bar, digits, drain } from './tallies';

/** Digits that are plain blocks, each a dot wider than the last. */
const font = digits(((text: string) => {
	const [width, height, wide] = [20, 28, 3 + Number(text)];
	return { width, height, foot: 21, on: Uint8Array.from({ length: width * height }, (_, i) => Number(i % width >= 2 && i % width < 2 + wide && i >= 10 * width && i < 21 * width)) };
}) as unknown as Parameters<typeof digits>[0]);
const camera = new PerspectiveCamera(55, 853 / 480, 0.05, 40);
camera.updateMatrixWorld();
const ahead = new Vector3(0, 0, -4);
const hurt = (of: object, much: number, vital = true) => ({ of, much, at: ahead, vital });
const pieces = (t: Tallies) => t.set(camera, 853, 480, font);

describe('the numbers off a wound', () => {
	it('are written in digits with ink round them', () => {
		expect(font.height).toBe(13);
		expect(font.wide).toEqual(Array.from({ length: 10 }, (_, n) => n + 5));
		expect(font.data).toHaveLength(font.width * font.height);
		expect(font.data[0]).toBe(128);
		expect(font.data[font.width + 1]).toBe(255);
	});

	it('are one for all that a blow does at once, and another for the next', () => {
		const [t, foe] = [new Tallies(), {}];
		t.add(hurt(foe, 4), 'foe');
		t.add(hurt(foe, 2, false), 'foe');
		expect(t.numbers.map((n) => [n.much, n.vital])).toEqual([[6, true]]);
		t.update(0.4);
		t.add(hurt(foe, 4), 'foe');
		t.add(hurt({}, 4), 'friend');
		expect(t.numbers.map((n) => n.much)).toEqual([6, 4, 4]);
		for (let i = 0; i < 60; i++) t.update(1 / 60);
		expect(t.numbers).toEqual([]);
	});

	it('add up to all that was lost, however little each time', () => {
		const [t, foe] = [new Tallies(), {}];
		let told = 0;
		for (let i = 0; i < 40; i++) {
			t.add(hurt(foe, 0.3), 'foe');
			told += t.numbers.reduce((n, { much }) => n + much, 0);
			t.numbers = [];
		}
		expect(told).toBeGreaterThanOrEqual(11);
		expect(told).toBeLessThanOrEqual(12);
	});

	it('are never more than there is room for', () => {
		const t = new Tallies();
		for (let i = 0; i < 100; i++) t.add(hurt({}, 5000), 'foe');
		t.bars = Array.from({ length: 40 }, () => Object.assign(bar(0.5), { at: ahead }));
		expect(t.numbers).toHaveLength(NUMBERS);
		expect(pieces(t)).toBe(NUMBERS * 3 + 16);
	});

	it('are not drawn for what is behind', () => {
		const t = new Tallies();
		t.add({ ...hurt({}, 4), at: new Vector3(0, 0, 4) }, 'foe');
		expect(pieces(t)).toBe(0);
	});

	it('are kept only until they are asked for, and not without end', () => {
		for (let i = 0; i < 100; i++) suffers({}, 1, ahead);
		suffers({}, 0, ahead);
		expect(suffered()).toHaveLength(64);
		expect(suffered()).toEqual([]);
	});
});

describe('a bar', () => {
	const y = (at: Vector3) => {
		const t = new Tallies();
		t.bars = [Object.assign(bar(1), { at })];
		return t.set(camera, 853, 480, font, 82) ? (t as unknown as { place: { getY(i: number): number } }).place.getY(0) : null;
	};

	it('stays below what is told at the top, however near or far they are', () => {
		expect(y(new Vector3(0, 0, -4))).toBe(240);
		expect(y(new Vector3(0, 1.8, -2))).toBe(82);
		expect(y(new Vector3(0, 4.5, -10))).toBe(82);
	});

	it('is not drawn for one farther off who is over the picture', () => {
		expect(y(new Vector3(0, 9, -10))).toBeNull();
	});

	it('shows what was just lost for a moment, and then lets it run out', () => {
		const b = bar(1);
		drain(b, 0.6, 0.016);
		expect([b.left, b.was]).toEqual([0.6, 1]);
		drain(b, 0.6, 0.2);
		expect(b.was).toBe(1);
		for (let i = 0; i < 60; i++) drain(b, 0.6, 1 / 60);
		expect(b.was).toBe(0.6);
		drain(b, 0.9, 1 / 60);
		expect([b.left, b.was]).toEqual([0.9, 0.9]);
	});
});
