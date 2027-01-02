import { describe, expect, it } from 'vitest';
import { Flight, LEG, Way, type Bat } from './bat';

const way = new Way([{ x: 0, z: 0 }, { x: 0, z: 10 }, { x: 10, z: 10 }, { x: 10, z: 30 }]);
const bats = (): Bat[] => [0, 1, 2].map((i) => ({ lag: i, side: 0, phase: 0, d: 0 }));
const fly = (f: Flight, seconds: number) => {
	for (let t = 0; t < seconds; t += 1 / 60) f.update(1 / 60);
};

describe('a flight of bats', () => {
	it('goes a leg at a time, and waits after each for someone', () => {
		const f = new Flight(way, 0, bats(), (_, most) => most);
		fly(f, 20);
		expect([f.mode, f.from]).toEqual(['hang', 0]);
		expect(f.startle()).toBe(true);
		expect(f.startle()).toBe(false);
		fly(f, 10);
		expect([f.mode, f.from]).toEqual(['hang', LEG]);
		expect(f.bats.every((b) => b.d === LEG && f.down(b) === 0)).toBe(true);
		for (let i = 0; i < 9 && f.mode !== 'gone'; i++) (f.startle(), fly(f, 10));
		expect([f.mode, f.from]).toEqual(['gone', way.long]);
	});

	it('stays where it is while something shut is right before it', () => {
		let open = false;
		const f = new Flight(way, 5, bats(), (from, most) => (open ? most : from + 0.5));
		expect(f.startle()).toBe(false);
		expect(f.mode).toBe('hang');
		open = true;
		expect(f.startle()).toBe(true);
	});

	it('waits in the air while something is shut before one of them, and goes on once it is open', () => {
		let shut = false;
		const f = new Flight(way, 0, bats(), (_, most) => most, (d) => shut && d > 5 && d < 6);
		f.startle();
		fly(f, 1);
		shut = true;
		fly(f, 10);
		expect([f.mode, f.held]).toEqual(['fly', true]);
		expect(f.bats[0].d).toBeLessThan(6);
		expect(f.bats[0].d - f.bats[2].d).toBeCloseTo(2);
		shut = false;
		fly(f, 10);
		expect([f.mode, f.held, f.from]).toEqual(['hang', false, LEG]);
	});

	it('moves without a jump, from the ceiling and back', () => {
		const f = new Flight(way, 0, bats(), (_, most) => most);
		f.startle();
		let was = f.bats.map((b) => [b.d, f.down(b)]);
		for (let i = 0; i < 600; i++) {
			f.update(1 / 60);
			const now = f.bats.map((b) => [b.d, f.down(b)]);
			now.forEach(([d, down], k) => {
				expect(d - was[k][0]).toBeGreaterThanOrEqual(0);
				expect(d - was[k][0]).toBeLessThan(0.1);
				expect(Math.abs(down - was[k][1])).toBeLessThan(0.06);
			});
			was = now;
		}
	});

	it('rounds corners off to the inside', () => {
		for (let d = 0; d <= way.long; d += 0.1) {
			const { x, z } = way.at(d);
			expect(x >= 0 && x <= 10 && z >= 0 && z <= 30).toBe(true);
		}
		expect(way.long).toBeLessThan(40);
	});
});
