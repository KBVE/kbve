import { describe, expect, it } from 'vitest';
import { SOLIDS } from './room';
import { Walker } from './walker';

const run = (w: Walker, seconds: number, dx = 0, dz = 0) => {
	let top = w.y;
	for (let t = 0; t < seconds; t += 1 / 120) {
		w.step(1 / 120, dx, dz);
		top = Math.max(top, w.y);
	}
	return top;
};

describe('the walker', () => {
	it('jumps, lands once where it left, and not again without a press', () => {
		const w = new Walker(0, 0);
		w.jump();
		let landings = 0;
		let top = 0;
		for (let i = 0; i < 240; i++) {
			w.step(1 / 120, 0, 0);
			landings += w.landed ? 1 : 0;
			top = Math.max(top, w.y);
		}
		expect(top).toBeGreaterThan(0.8);
		expect(top).toBeLessThan(1);
		expect([landings, w.y, w.grounded]).toEqual([1, 0, true]);
	});

	it('jumps the same height at any frame rate', () => {
		const tops = [1 / 30, 1 / 60, 1 / 144].map((dt) => {
			const w = new Walker(0, 0);
			w.jump();
			let top = 0;
			for (let t = 0; t < 1; t += dt) {
				w.step(dt, 0, 0);
				top = Math.max(top, w.y);
			}
			return top;
		});
		expect(Math.max(...tops) - Math.min(...tops)).toBeLessThan(0.02);
	});

	it('gets onto the small crate with a jump, off it by walking, and never through it', () => {
		const crate = SOLIDS.find((s) => s.h === 0.8)!;
		const w = new Walker(crate.x, crate.z + 1.2);
		run(w, 1, 0, -1);
		expect(w.y).toBe(0);
		expect(w.z).toBeGreaterThan(crate.z + crate.d / 2);
		w.jump();
		run(w, 1, 0, -1);
		expect([w.y, w.grounded]).toEqual([0.8, true]);
		run(w, 1, 0, 1);
		expect([w.y, w.grounded]).toEqual([0, true]);
	});

	it('keeps its head under the ceiling from the top of a crate', () => {
		const crate = SOLIDS.find((s) => s.h === 1)!;
		const w = new Walker(crate.x, crate.z);
		w.y = 1;
		w.jump();
		expect(run(w, 1) + 1.62).toBeLessThan(3.3);
	});
});
