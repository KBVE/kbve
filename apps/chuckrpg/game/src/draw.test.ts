import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Spray, Stains, volume } from './blood';
import { Draw, FULL, REACHES, SPENT, harm, type Met } from './draw';
import { scene } from './psx';
import { struck } from './room';

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
const hand = v(0, 1.3, 0);

function pit(stains: [number, number, number][]) {
	const lying = new Stains();
	for (const [x, z, size] of stains) lying.add(struck(v(x, 1, z), v(x, -1, z))!, v(0, -1, 0), size);
	const spray = new Spray(struck, lying);
	const taken = new Set<object>();
	const draw = new Draw(() => lying.pool(hand, REACHES, taken, () => true), () => spray);
	const way: { meets: (a: Vector3, b: Vector3) => Met | null } = { meets: struck };
	const run = (seconds: number, each = () => {}) => {
		let hit = null;
		for (let i = 0; i < seconds * 60; i++) {
			scene.uNow.value += 1 / 60;
			hit = draw.update(1 / 60, hand, way.meets) ?? hit;
			spray.update(1 / 60);
			each();
		}
		return hit;
	};
	return { lying, spray, draw, run, way };
}

describe('blood drawn to the hand', () => {
	const pools: [number, number, number][] = [[2, 0, 0.12], [2.1, 0.1, 0.1], [-1, 2, 0.15], [0, -2, 0.08]];
	const all = pools.reduce((sum, [, , size]) => sum + volume(size), 0);

	it('leaves the floor as it fills the ball, and none is made or lost', () => {
		const { lying, draw, run } = pit(pools);
		expect(lying.total).toBeCloseTo(all, 9);
		draw.call(hand, v(1, 0, 0));
		run(0.2);
		draw.update(0, hand, struck);
		run(5, () => expect(lying.total + draw.total).toBeCloseTo(all, 8));
		expect(lying.total).toBeLessThan(all * 1e-3);
		expect(draw.volume).toBeGreaterThan(all * 0.999);
		expect(draw.centre.distanceTo(hand)).toBeLessThan(0.02);
	});

	it('comes up from under what lies on the floor', () => {
		let left = 1e-4;
		const take = (much: number) => {
			const got = Math.min(much, left);
			left -= got;
			return got;
		};
		const from = { at: () => (left > 0 ? v(1, 0.01, 0) : null), out: () => v(0.1, -1, 0).normalize(), take };
		let given = false;
		const draw = new Draw(() => (given ? null : ((given = true), from)), () => new Spray(struck, new Stains()));
		draw.call(hand, v(1, 0, 0));
		let seen = 0;
		for (let i = 0; i < 90; i++) {
			draw.update(1 / 60, hand, struck);
			const g = draw.streams.geometry;
			const p = g.getAttribute('position');
			const { start, count } = g.drawRange;
			for (let k = start; draw.streams.visible && k < Math.min(p.count, start + count); k++, seen++) expect(p.getY(k)).toBeGreaterThan(-0.06);
		}
		expect(seen).toBeGreaterThan(0);
		expect(left).toBe(0);
	});

	it('is partly used up by every throw, and the rest is still in the room', () => {
		const { lying, draw, run } = pit(pools);
		for (let n = 0, was = all; n < 3; n++, was = lying.total) {
			draw.call(hand, v(1, 0, 0));
			run(5);
			draw.release(v(1, 0, 0));
			const hit = run(4)!;
			expect(hit.at.x).toBeGreaterThan(6.9);
			// What landed past its reach is not there for the next.
			expect(hit.volume).toBeGreaterThan(n ? 0 : was * 0.6);
			expect(draw.total).toBe(0);
			expect(lying.total).toBeCloseTo(was - hit.volume * SPENT, 6);
		}
		expect(lying.total).toBeLessThan(all * (1 - SPENT * 0.8));
	});

	it('comes faster the more there is about', () => {
		const filled = (about: number) => {
			const { draw, run } = pit(pools);
			draw.call(hand, v(1, 0, 0), about);
			let frames = 0;
			run(5, () => void (frames += +(draw.volume < all * 0.8)));
			return frames;
		};
		expect(filled(FULL * 3)).toBeLessThan(filled(FULL) * 0.85);
		expect(filled(FULL)).toBeLessThan(filled(0));
	});

	it('is no more and no less for all stood still while it was called, and hits nothing till that is over', () => {
		const { draw, run } = pit(pools);
		draw.call(hand, v(1, 0, 0));
		run(1);
		const was = [draw.volume, draw.total];
		expect(was[0]).toBeGreaterThan(0);
		for (let i = 0; i < 300; i++) {
			draw.call(hand, v(1, 0, 0));
			expect(draw.update(0, hand, struck)).toBeNull();
		}
		expect([draw.volume, draw.total]).toEqual(was);
		draw.release(v(1, 0, 0));
		for (let i = 0; i < 300; i++) expect(draw.update(0, hand, struck)).toBeNull();
		expect(run(4)).not.toBeNull();
	});

	it('falls when it is let go before any reaches the hand', () => {
		const { lying, draw, run } = pit(pools);
		draw.call(hand, v(1, 0, 0));
		run(0.25);
		expect(draw.volume).toBe(0);
		expect(draw.total).toBeGreaterThan(0);
		draw.release(v(1, 0, 0));
		run(3);
		expect(lying.total).toBeCloseTo(all, 6);
	});

	it('goes on through with what it is let keep, and loses some at each thing it meets', () => {
		const { lying, draw, run, way } = pit(pools);
		draw.call(hand, v(1, 0, 0));
		run(5);
		const held = draw.volume;
		let through = 0;
		way.meets = (a, b) => {
			if (through || b.x < 3) return struck(a, b);
			through++;
			return { at: v(3, 1.3, 0), normal: v(-1, 0, 0), keep: held / 2 };
		};
		draw.release(v(1, 0, 0));
		const last = run(4)!;
		expect(through).toBe(1);
		expect(last.volume).toBeLessThanOrEqual(held / 2);
		expect(last.volume).toBeGreaterThan(held * 0.3);
		expect(last.at.x).toBeGreaterThan(6.9);
		expect(lying.total).toBeLessThan(all * (1 - SPENT / 2));
		expect(lying.total).toBeGreaterThan(all * (1 - SPENT) * 0.99);
	});

	it('is drawn to a point as it fills, and holds as much blood as it did round', () => {
		const { draw, run } = pit(Array.from({ length: 80 }, (_, i) => [(i % 9) * 0.5 - 2, Math.floor(i / 9) * 0.4 - 2, 0.16]));
		draw.call(hand, v(0, 0, -1));
		run(8);
		draw.release(v(0, 0, -1));
		run(0.15);
		const p = draw.ball.geometry.getAttribute('position');
		const at = Array.from({ length: p.count }, (_, i) => new Vector3().fromBufferAttribute(p, i));
		let size = 0;
		for (let i = 0; i < at.length; i += 3) size += at[i].dot(at[i + 1].clone().cross(at[i + 2])) / 6;
		const [long, wide] = [Math.max(...at.map((a) => -a.z)), Math.max(...at.map((a) => Math.abs(a.x)))];
		expect(long / wide).toBeGreaterThan(4);
		expect(size / draw.volume).toBeGreaterThan(0.75);
		expect(size / draw.volume).toBeLessThan(1.25);
	});

	it('strikes harder the more there is', () => {
		expect(harm(0)).toBeLessThan(1);
		expect(harm(FULL / 2)).toBeGreaterThan(harm(FULL / 8) + 1);
		expect(harm(FULL)).toBe(4);
		expect(harm(FULL * 2)).toBe(4);
	});

	it('holds only so much, comes only from near, and does nothing where there is none', () => {
		const deep = pit(Array.from({ length: 80 }, (_, i) => [(i % 9) * 0.5 - 2, Math.floor(i / 9) * 0.4 - 2, 0.16]));
		deep.draw.call(hand, v(1, 0, 0));
		deep.run(6);
		expect(deep.draw.total).toBeLessThanOrEqual(FULL + 1e-6);
		expect(deep.draw.total).toBeGreaterThan(FULL * 0.9);
		const far = pit([[6.5, 6.5, 0.2]]);
		far.draw.call(hand, v(1, 0, 0));
		far.run(1);
		far.draw.release(v(1, 0, 0));
		expect(far.run(1)).toBeNull();
		expect(far.lying.total).toBeCloseTo(volume(0.2), 9);
	});
});
