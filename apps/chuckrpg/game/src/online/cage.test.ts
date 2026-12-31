import { describe, expect, it } from 'vitest';
import { middle, Ride } from '../lift';
import { SHARED } from '../save';
import { shaft } from '../shaft';
import { FLOORS } from '../floors';
import { APART } from '../stairs';
import { SPAN } from '../dungeon';
import zone from '../../sim/src/cage.rs?raw';
import { beside, Cage, heed, read, STEPS, type Told } from './cage';

const TICK = 1 / 60;
/** A page whose player is on `level`, in the cage or not, that hears of `told` for some seconds. */
function page(level: number, inside: boolean) {
	const ride = new Ride();
	const p = {
		ride,
		level,
		inside,
		hears(told: Told, seconds: number) {
			for (let t = 0; t < seconds; t += TICK) {
				if (!heed(ride, told, p.level, p.inside)) {
					if (ride.step !== 'away') ride.parts(TICK);
					continue;
				}
				const come = ride.update(TICK, () => told.step !== 'held', () => true, () => told.step === 'shuts');
				if (come === 'shut' && !p.inside) ride.leave();
				if (come === 'over') p.level = ride.to;
			}
			return p;
		},
	};
	return p;
}
const does = (step: Told['step'], floor: number, to = floor): Told => ({ step, floor, to });

describe('the cage all share', () => {
	it('is where the zone has it', () => {
		const [, x, z] = /MIDDLE: \[f32; 2\] = \[([\d.]+), ([\d.]+)\]/.exec(zone)!.map(Number);
		const at = middle(shaft(SHARED), 0);
		expect(at.x).toBeCloseTo(x);
		expect(at.z).toBeCloseTo(z);
		expect(middle(shaft(SHARED), 1).x - at.x).toBeCloseTo(APART * SPAN);
		expect(Number(/FLOORS: i32 = (\d+)/.exec(zone)![1])).toBe(FLOORS.length);
	});

	it('is read as the zone tells of it', () => {
		const told = [...zone.slice(zone.indexOf('pub enum Step'), zone.indexOf('#[derive(Resource')).matchAll(/^ {4}(\w+),$/gm)].map((m) => m[1].toLowerCase());
		expect(told).toEqual([...STEPS]);
		expect(read(1 + 5 + 8 * 3 + 64 * 1)).toEqual(does('goes', 3, 1));
	});

	it('sends a pull of a lever and no more', () => {
		const sent: unknown[] = [];
		new Cage({ mark: (...a: unknown[]) => a as never }, (f) => sent.push(f)).pull('0,2,lift call');
		expect(sent).toEqual([['0,2,lift call', 4, 1, new Float32Array()]]);
	});

	it('comes, takes who is in it and leaves the others behind shut doors', () => {
		const [rider, stays, waits] = [page(0, true), page(0, false), page(2, false)];
		const all = [rider, stays, waits];
		for (const p of all) p.hears(does('comes', 3, 0), 3);
		for (const p of all) p.hears(does('open', 0), 2);
		expect(all.map((p) => p.ride.open)).toEqual([1, 1, 0]);
		for (const p of all) p.hears(does('shuts', 0, 2), 1.4);
		for (const p of all) p.hears(does('goes', 0, 2), 9);
		expect(rider.level).toBe(2);
		expect(stays.ride.step).toBe('away');
		expect(waits.ride.open).toBe(0);
		for (const p of all) p.hears(does('open', 2), 3);
		expect(all.map((p) => p.ride.open)).toEqual([1, 0, 1]);
	});

	it('does not set out before the zone has it go, and opens for whoever is between its doors', () => {
		const p = page(1, true).hears(does('open', 1), 2).hears(does('shuts', 1, 0), 3);
		expect([p.ride.step, p.ride.open]).toEqual(['shuts', 0]);
		p.hears(does('held', 1, 0), 2);
		expect(p.ride.open).toBe(1);
		p.hears(does('shuts', 1, 0), 0.5).hears(does('open', 1), 2);
		expect([p.ride.step, p.ride.open]).toEqual(['still', 1]);
	});

	it('takes along whoever stepped in before its doors were open to them', () => {
		const p = page(1, true).hears(does('open', 1), 0.3).hears(does('goes', 1, 3), 15);
		expect([p.level, p.ride.open]).toEqual([3, 1]);
	});

	it('opens again to whoever slips in as its doors go to', () => {
		const p = page(1, false).hears(does('open', 1), 2).hears(does('comes', 1, 3), 0.4);
		expect(p.ride.open).toBeLessThan(1);
		p.inside = true;
		p.hears(does('comes', 1, 3), 2);
		expect(p.ride.open).toBe(1);
		p.inside = false;
		p.hears(does('comes', 3, 0), 0.5).hears(does('comes', 0, 1), 2).hears(does('open', 1), 2);
		expect(p.ride.open).toBe(1);
	});

	it('goes by itself where the zone is not heard of again', () => {
		expect(page(1, true).hears(does('open', 1), 2).hears(does('shuts', 1, 0), 25).ride.open).toBe(1);
	});

	it('shows who rides along on the same floor, and nobody else', () => {
		const at = shaft(SHARED);
		const [low, high] = [middle(at, 2), middle(at, 0)];
		const seen = beside({ x: low.x + 1, z: low.z - 0.5, yaw: 2 }, at, 0, [0, 2]);
		expect(seen).toEqual({ x: expect.closeTo(high.x + 1), z: high.z - 0.5, yaw: 2 });
		for (const off of [{ x: high.x, z: high.z }, { x: low.x, z: low.z - 8 }, { x: middle(at, 3).x, z: low.z }]) expect(beside(off, at, 0, [0, 2])).toBe(off);
	});

	it('shuts nobody in, wherever it goes', () => {
		for (const told of [does('shut', 3), does('comes', 1, 2), does('goes', 2, 3), does('open', 2)]) {
			const p = page(0, true).hears(told, 2);
			expect(p.ride.open, told.step).toBe(1);
			p.inside = false;
			p.hears(told, 2);
			expect(p.ride.step, told.step).toBe('away');
		}
	});
});
