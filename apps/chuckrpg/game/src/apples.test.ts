import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { APPLES, apple, seated, skinned } from './apples';
import { catalogue, model, takes } from './catalogue';
import { putId } from './ledger';
import { gather, lone } from './things';
import { SETS, trinket } from './trinkets';

const span = (g: BufferGeometry) => {
	const u = Array.from({ length: g.getAttribute('uv').count }, (_, i) => g.getAttribute('uv').getX(i));
	return [Math.min(...u), Math.max(...u)];
};

describe('apples', () => {
	it('are of one shape and size, each in its own skin', () => {
		for (const [i, ref] of APPLES.entries()) {
			const g = apple(ref);
			const [low, high] = span(g);
			expect(low).toBeGreaterThanOrEqual(i / APPLES.length);
			expect(high).toBeLessThanOrEqual((i + 1) / APPLES.length);
			g.computeBoundingBox();
			const size = g.boundingBox!.getSize(new Vector3());
			for (const v of size.toArray()) expect(v).toBeGreaterThan(0.06);
			for (const v of size.toArray()) expect(v).toBeLessThan(0.085);
		}
	});

	it('stand where the house had one, and leave the house its own colours when one is given another skin', () => {
		const was = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(9), 3)).setAttribute('aOpen', new BufferAttribute(new Float32Array(3).fill(0.4), 1));
		const tag = { id: 2286823426, name: 'SM_Apple_A', x: 1, y: 2, z: 3, half: 0.04, high: 0.08 };
		const g = seated(tag, was);
		g.computeBoundingBox();
		expect(g.boundingBox!.min.y).toBeCloseTo(2);
		expect(g.getAttribute('aOpen').getX(5)).toBeCloseTo(0.4);
		const { geometry, items } = gather([{ geometry: g, tag }]);
		const before = span(geometry);
		expect(span(skinned(lone(geometry, items[0]), 'golden-apple'))[0]).toBeGreaterThanOrEqual(2 / APPLES.length);
		expect(span(geometry)).toEqual(before);
	});

	it('are put down wherever a red one is, and taken as what they are', () => {
		for (const ref of APPLES) {
			expect(trinket(SETS[ref]!).ref).toBe(ref);
			expect(model(ref)).toBe(model('apple'));
			for (const house of catalogue().values()) for (const s of house.slots) expect(takes(house, s.into, s.slot, ref), `${putId(s)}`).toBe(takes(house, s.into, s.slot, 'apple'));
		}
	});
});
