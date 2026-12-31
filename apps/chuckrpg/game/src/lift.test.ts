import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { aboard, cage, cellOf, doorsOf, leaf, lifted, middle, Ride, RUN, type Shaft, walls } from './lift';
import { APART, LEVELS } from './stairs';
import { Warren } from './warren';

const shaft: Shaft = { own: 1, bz: 2, i: 2, j: 3 };
const yes = () => true;
/** Rides from 0 until something happens, and says how long that took. */
const until = (ride: Ride, what: string | null, ready = yes, clear = yes) => {
	for (let n = 1; n < 6000; n++) {
		const come = ride.update(1 / 60, clear, ready);
		if (what === null ? ride.step === 'still' : come === what) return n / 60;
	}
	return Infinity;
};
const waiting = () => {
	const ride = new Ride();
	ride.call();
	until(ride, null);
	return ride;
};

describe('a ride', () => {
	it('comes when it is called, shuts, goes and opens in the other level', () => {
		const ride = waiting();
		expect(ride.open).toBe(1);
		ride.go(0, 1);
		expect(until(ride, 'shut')).toBeLessThan(2);
		expect(until(ride, 'over')).toBeLessThan(8);
		expect(Math.abs(Math.abs(ride.sunk) - RUN)).toBeLessThan(0.1);
		expect(until(ride, 'there')).toBeLessThan(8);
		expect([ride.sunk, ride.open]).toEqual([0, 0]);
		until(ride, null);
		expect(ride.open).toBe(1);
	});

	it('looks the same on both sides of being moved, whichever way it goes and however long it waits', () => {
		for (const [from, to] of [[0, 1], [2, 0]])
			for (const waits of [0, 700, 1333]) {
				const ride = waiting();
				ride.go(from, to);
				until(ride, 'shut');
				let n = 0;
				let before = 0;
				const ready = () => n > waits;
				for (; n < 5000; n++) {
					before = ride.sunk;
					// Nothing of a landing is near the cage, which is out of sight beyond its roof or floor.
					if (n > waits && waits) expect(Math.abs(before)).toBeGreaterThan(RUN - 0.1);
					if (ride.update(1 / 60, yes, ready) === 'over') break;
				}
				const gone = ((((ride.sunk - before) % RUN) + RUN) % RUN);
				expect(Math.min(gone, RUN - gone)).toBeLessThan(0.05);
				expect(Math.sign(before)).toBe(Math.sign(to - from));
				expect(Math.sign(ride.sunk)).toBe(-Math.sign(to - from));
			}
	});

	it('does not shut on anyone, and goes nowhere until it is open', () => {
		const ride = new Ride();
		ride.go(0, 1);
		expect(ride.step).toBe('away');
		const open = waiting();
		open.go(0, 1);
		for (let i = 0; i < 300; i++) open.update(1 / 60, () => false, yes);
		expect([open.step, open.open]).toEqual(['shuts', 1]);
	});
});

describe('the shaft', () => {
	it('is at the same place in every level, with its doors shut until they open', () => {
		const warren = new Warren(7);
		warren.shaft = shaft;
		for (let level = 0; level < LEVELS; level++) {
			const { x, z } = cellOf(shaft, level);
			expect(x - level * APART * 16).toBe(cellOf(shaft, 0).x);
			for (const [dx, dz] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
				expect(warren.open(x + dx, z + dz)).toBe(true);
				expect(lifted(shaft, level, x + dx, z + dz)).toBe('shaft');
			}
			expect(lifted(shaft, level, x, z - 1)).toBe('doorway');
			const m = middle(shaft, level);
			expect(aboard(shaft, level, m)).toBe(true);
			const [door] = warren.fixtures(m, 5).filter((f) => f.id === doorsOf(shaft, level));
			const through = () => {
				const at = { x: door.x, z: door.z - 0.2 };
				warren.footing.collide(at, 0.3);
				return Math.abs(at.z - (door.z - 0.2)) < 1e-6;
			};
			expect(through()).toBe(false);
			warren.moving.set(door.id, 1);
			expect(through()).toBe(true);
		}
	});

	it('has a lever in the cage for every other level, all on their board', () => {
		const warren = new Warren(7);
		warren.shaft = shaft;
		for (let level = 0; level < LEVELS; level++) {
			const m = middle(shaft, level);
			const levers = warren.fixtures(m, CELL).filter((f) => f.says?.().startsWith('To '));
			expect(new Set(levers.map((f) => f.says?.())).size).toBe(LEVELS - 1);
			for (const f of levers) expect(f.x > m.x - 2.2 && f.x < m.x - 0.25).toBe(true);
		}
	});

	it('looks the same one run further on, away from its landing', () => {
		const p = walls().getAttribute('position');
		const at = (low: number) => {
			const all = [];
			for (let i = 0; i < p.count; i++) if (p.getY(i) > low + 0.01 && p.getY(i) < low + 3) all.push([p.getX(i), p.getY(i) - low, p.getZ(i)].map((v) => v.toFixed(2)).join());
			return all.sort();
		};
		expect(at(RUN)).toEqual(at(-RUN));
	});

	it('has a cage that fits in it', () => {
		for (const g of [cage(), leaf()]) {
			const { array } = g.getAttribute('position');
			expect(array.every(Number.isFinite)).toBe(true);
			for (let i = 0; i < array.length; i += 3) expect(Math.max(Math.abs(array[i]), Math.abs(array[i + 2]))).toBeLessThan(CELL + 1e-3);
		}
	});
});
