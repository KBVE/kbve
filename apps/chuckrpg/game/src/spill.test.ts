import { Matrix4, Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import { boughs } from './bough';
import { felled, named, offs } from './felling';
import { forest } from './nest';
import { Falling, carried, whole } from './spill';
import { KINDS } from './tree';
import { woods } from './valley';

const level = { collide() {}, ground: () => 0 };
const nest = { id: 'n', x: 3, y: 2.6, z: -2, out: { x: 1, z: 0 }, own: 0.3, on: ['a', 'a#2'] as [string, string] };
afterEach(() => {
	felled.gone = new Map();
	felled.moves.clear();
});

describe('a nest in a tree', () => {
	it('lies on a bough that can be cut off its tree', () => {
		const byName = new Map(woods().map((t) => [named(t), t]));
		const all = forest();
		expect(all.length).toBeGreaterThan(3);
		for (const { on } of all) {
			const [name, bough] = on!;
			const [n] = offs([bough], name);
			expect(boughs(KINDS[byName.get(name)!.kind]).map((b) => b.n)).toContain(n);
		}
	});

	it('is there while both stand, goes with either, and is gone after', () => {
		expect(carried(nest)).toBeNull();
		felled.gone = new Map([['a#1', 9], ['b', 9]]);
		expect(carried(nest)).toBeNull();
		const by = new Matrix4();
		felled.gone = new Map([['a#2', 9]]);
		felled.moves.set('a#2', by);
		expect(carried(nest)).toBe(by);
		felled.moves.clear();
		expect(carried(nest)).toBe('gone');
		felled.gone = new Map([['a', 9]]);
		expect(carried(nest)).toBe('gone');
		expect(carried({ on: undefined })).toBeNull();
	});

	it('rides on what falls, then tumbles to the ground and strikes it once', () => {
		const f = new Falling(nest, 1, level);
		let [hits, t] = [0, 0];
		for (; !f.lies && t < 10; t += 1 / 60) {
			const by = t < 0.6 ? new Matrix4().makeTranslation(0, -0.5 * 9.8 * t * t, 0) : ('gone' as const);
			if (f.update(1 / 60, by)) hits++;
			if (t < 0.3) expect(f.at.x).toBeCloseTo(3);
		}
		expect(t).toBeLessThan(9);
		expect(hits).toBe(1);
		expect(f.at.y).toBeGreaterThan(0);
		expect(f.at.y).toBeLessThan(0.2);
	});

	it('is tipped out by a tree that goes over', () => {
		const f = new Falling(nest, 0, level);
		const over = (a: number) => new Matrix4().makeRotationAxis(new Vector3(0, 0, 1), -a);
		for (let t = 0; t < 8; t += 1 / 60) f.update(1 / 60, over(Math.min(1.5, t * t * 0.6)));
		expect(f.lies).toBe(true);
	});

	it('keeps some of its eggs', () => {
		const rolls = [0.1, 0.9, 0.4, 0.6];
		expect(whole(4, () => rolls.pop()!)).toBe(2);
	});
});
