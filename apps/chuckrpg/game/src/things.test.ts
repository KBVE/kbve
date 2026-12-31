import { Box3, BoxGeometry, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { gather, hide, pick, show, walled, type Tag } from './things';

const tag = (id: number, name: string): Tag => ({ id, name, x: 0, y: 0, z: 0, half: 0, high: 0 });
const box = (w: number, x: number, y: number, z: number) => new BoxGeometry(w, w, w).translate(x, y, z);

const made = () => {
	const flat = box(0.2, 0, 0, 3).toNonIndexed();
	return gather([
		{ geometry: box(0.2, 0, 0, 1), tag: tag(7, 'SM_Apple_01') },
		{ geometry: box(1, 5, 0, 0) },
		{ geometry: flat, tag: tag(9, 'SM_Mug_01') },
	]);
};

describe('things', () => {
	it('gathers every part into one indexed draw, with the range and box of each tagged one', () => {
		const { geometry, items } = made();
		expect(geometry.index!.array).toBeInstanceOf(Uint32Array);
		expect(geometry.getAttribute('position').count).toBe(24 + 24 + 36);
		expect(geometry.getAttribute('aOpen').itemSize).toBe(1);
		expect(items.map((i) => [i.id, i.name, i.start, i.count])).toEqual([
			[7, 'SM_Apple_01', 0, 36],
			[9, 'SM_Mug_01', 72, 36],
		]);
		expect(items[0]!.box.min.toArray()).toEqual([-0.1, -0.1, 0.9].map((v) => expect.closeTo(v)));
		expect(items[1]!.box.max.toArray()).toEqual([0.1, 0.1, 3.1].map((v) => expect.closeTo(v)));
		const index = geometry.index!.array;
		expect(Math.min(...index.slice(36, 72))).toBe(24);
		expect(Math.min(...index.slice(72))).toBe(48);
	});

	it('hides an item as nothing and shows it again exactly, each twice over', () => {
		const { geometry, items } = made();
		const was = Uint32Array.from(geometry.index!.array);
		const apple = items[0]!;
		const mug = items[1]!;
		hide(geometry, mug);
		hide(geometry, mug);
		const now = geometry.index!.array;
		expect(new Set(now.slice(mug.start, mug.start + mug.count)).size).toBe(1);
		expect(Array.from(now.slice(0, mug.start))).toEqual(Array.from(was.slice(0, mug.start)));
		expect(geometry.index!.updateRanges).toEqual([{ start: mug.start, count: mug.count }]);
		show(geometry, mug);
		show(geometry, mug);
		expect(Array.from(geometry.index!.array)).toEqual(Array.from(was));
		hide(geometry, apple);
		expect(Array.from(now.slice(apple.count))).toEqual(Array.from(was.slice(apple.count)));
	});

	it('picks the nearest thing along the look, within reach, leaving out the hidden', () => {
		const { items } = made();
		const eye = new Vector3(0, 0, -1);
		const ahead = new Vector3(0, 0, 2);
		expect(pick(items, eye, ahead, 5)?.item.id).toBe(7);
		expect(pick(items, eye, ahead, 1.5)).toBeNull();
		expect(pick(items, eye, ahead, 5, new Set([7]))?.item.id).toBe(9);
		expect(pick(items, eye, new Vector3(1, 0, 0), 5)).toBeNull();
	});

	it('picks a thing too small to aim at', () => {
		const { items } = gather([{ geometry: box(0.04, 0, 0, 1), tag: tag(3, 'SM_Ring_01') }]);
		expect(pick(items, new Vector3(0.05, 0, 0), new Vector3(0, 0, 1), 2)?.item.id).toBe(3);
		expect(pick(items, new Vector3(0.1, 0, 0), new Vector3(0, 0, 1), 2)).toBeNull();
	});

	it('picks what stands within what the ray meets first', () => {
		const basket = { id: 1, name: 'basket', start: 0, count: 3, box: new Box3(new Vector3(-0.4, 0, 1), new Vector3(0.4, 0.4, 1.8)) };
		const apple = { id: 2, name: 'apple', start: 3, count: 3, box: new Box3(new Vector3(-0.04, 0.1, 1.36), new Vector3(0.04, 0.18, 1.44)) };
		const eye = new Vector3(0, 0.14, 0);
		expect(pick([basket, apple], eye, new Vector3(0, 0, 1), 3)?.item.id).toBe(2);
		expect(pick([basket, apple], eye, new Vector3(0, 0, 1), 3)?.far).toBeCloseTo(1.34, 2);
		expect(pick([basket, apple], eye, new Vector3(0, 0, 1), 3, new Set([2]))?.item.id).toBe(1);
		expect(pick([basket, apple], eye, new Vector3(0.3, 0, 1), 3)?.item.id).toBe(1);
	});

	it('tells a wall between the eye and a thing', () => {
		const wall = { x: 0, z: 0, yaw: Math.PI / 2, w: 4, d: 0.2 };
		expect(walled([wall], { x: -1, z: 0 }, { x: 1, z: 0 })).toBe(true);
		expect(walled([wall], { x: 0.5, z: -1 }, { x: 0.5, z: 1 })).toBe(false);
		expect(walled([{ ...wall, yaw: 0 }], { x: 0, z: -1 }, { x: 0, z: 1 })).toBe(true);
		expect(walled([{ ...wall, yaw: 0 }], { x: 0, z: -1 }, { x: 0, z: -0.5 })).toBe(false);
		expect(walled([{ ...wall, yaw: 0 }], { x: 3, z: -1 }, { x: 3, z: 1 })).toBe(false);
		expect(walled([{ ...wall, yaw: 0 }], { x: 0, z: -1 }, { x: 0, z: 0.05 })).toBe(false);
	});
});
