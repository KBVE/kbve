import { Object3D, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Ragdoll } from './ragdoll';
import { collide, ground, struck } from './room';
import { cutAt, without } from './sever';
import { BONES, body } from './skeleton.fixture';

const place = (o: Object3D, name: string) => o.getObjectByName(name)!.getWorldPosition(new Vector3());
const level = { collide, ground, struck };

describe('a body that falls', () => {
	it('ends lying on the floor, at rest, with its bones as long as they were', () => {
		for (const [x, z] of [[1, 0], [-0.7, 0.7], [0, -1]]) {
			const b = body();
			const long = BONES.filter(([, under]) => under).map(([name, under]) => place(b, name).distanceTo(place(b, under)));
			const fall = new Ragdoll(b, new Vector3(x, 0, z), level);
			let most = 0;
			for (let i = 0; i < 60 * 8; i++) {
				fall.update(1 / 60);
				for (const [name] of BONES) {
					const p = place(b, name);
					expect(p.y).toBeGreaterThan(-0.12);
					most = Math.max(most, p.y);
				}
			}
			expect(most).toBeLessThan(1.75);
			expect(place(b, 'head').y).toBeLessThan(0.5);
			expect(fall.middle().y).toBeLessThan(0.45);
			expect(fall.still).toBe(true);
			BONES.filter(([, under]) => under).forEach(([name, under], i) => expect(place(b, name).distanceTo(place(b, under))).toBeCloseTo(long[i], 5));
		}
	});

	it('does not move in the frame it lets go', () => {
		const b = body(0.5, 0.5);
		const before = BONES.map(([name]) => place(b, name));
		new Ragdoll(b, new Vector3(1, 0, 0), level).update(1 / 120);
		BONES.forEach(([name], i) => expect(place(b, name).distanceTo(before[i])).toBeLessThan(0.03));
	});

	it('is not held up by a leg it has lost, and moves again when it is struck', () => {
		const b = body();
		const fall = new Ragdoll(b, new Vector3(0.5, 0, 0.5), level, without(without(0, cutAt('thigh_l', 0)), cutAt('head', 0)));
		for (let i = 0; i < 60 * 8; i++) fall.update(1 / 60);
		expect(fall.still).toBe(true);
		expect(fall.middle().y).toBeLessThan(0.45);
		const lay = fall.middle();
		fall.push(new Vector3(2, 1, 0), lay);
		for (let i = 0; i < 60; i++) fall.update(1 / 60);
		expect(fall.middle().x).toBeGreaterThan(lay.x + 0.05);
	});
});
