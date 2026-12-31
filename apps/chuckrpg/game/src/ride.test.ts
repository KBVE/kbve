import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { GAITS, along, gait, mounted, ride, type Reins } from './ride';

const run = (seconds: number, r = mounted(0), reins: Reins = { ahead: 1, spurs: false, looks: 0 }) => {
	for (let t = 0; t < seconds; t += 1 / 60) ride(r, 1 / 60, reins);
	return r;
};

describe('riding', () => {
	it('trots on W, walks when asked to, and stands without reins', () => {
		expect(run(3).speed).toBeCloseTo(GAITS.Trot, 3);
		expect(gait(run(3).speed)).toBe('Trot');
		const r = mounted(0);
		r.walks = true;
		expect(gait(run(3, r).speed)).toBe('Walk');
		expect(run(3, run(3), { ahead: 0, spurs: false, looks: 0 }).speed).toBe(0);
	});

	it('gallops with spurs until it is blown, then canters until it has its wind', () => {
		const r = run(4, mounted(0), { ahead: 1, spurs: true, looks: 0 });
		expect(gait(r.speed)).toBe('Gallop');
		run(12, r, { ahead: 1, spurs: true, looks: 0 });
		expect(r.blown).toBe(true);
		expect(gait(r.speed)).toBe('Canter');
		run(6, r, { ahead: 0, spurs: false, looks: 0 });
		expect(r.blown).toBe(false);
	});

	it('turns toward where the rider looks no faster than a quarter turn a second, leaning in at a gallop', () => {
		const r = run(4, mounted(0), { ahead: 1, spurs: true, looks: 0 });
		ride(r, 0.5, { ahead: 1, spurs: true, looks: 1 });
		expect(r.yaw).toBeCloseTo(Math.PI / 4, 3);
		run(0.6, r, { ahead: 1, spurs: true, looks: r.yaw, steer: -1 });
		expect(r.lean).toBeGreaterThan(0.15);
		expect(r.lean).toBeLessThanOrEqual((15 * Math.PI) / 180 + 1e-9);
	});

	it('is not led by a look round, nor by a look while it stands', () => {
		expect(run(1, mounted(0), { ahead: 1, spurs: false, looks: 2 }).yaw).toBe(0);
		expect(run(1, mounted(0), { ahead: 0, spurs: false, looks: 0.5 }).yaw).toBe(0);
	});

	it('turns on the spot as it is steered, slower than going on', () => {
		const r = run(1, mounted(0), { ahead: 0, spurs: false, looks: 0, steer: 1 });
		expect(r.yaw).toBeCloseTo(-Math.PI / 4, 2);
	});

	it('backs up slowly', () => {
		expect(run(3, mounted(0), { ahead: -1, spurs: false, looks: 0 }).speed).toBeCloseTo(-1.2, 3);
	});
});

describe('getting on and off', () => {
	const stops = [[0, new Vector3(0, 0, 0)], [0.5, new Vector3(1, 1, 0)], [1, new Vector3(1, 2, 2)]] as const;
	const at = (t: number) => along(t, stops, new Vector3()).toArray();

	it('starts and ends where it should, and passes through each stop', () => {
		expect([at(0), at(0.5), at(1), at(3)]).toEqual([[0, 0, 0], [1, 1, 0], [1, 2, 2], [1, 2, 2]]);
	});

	it('goes on without going back', () => {
		let last = -1;
		for (let t = 0; t <= 1; t += 0.01) {
			const y = at(t)[1];
			expect(y).toBeGreaterThanOrEqual(last - 1e-9);
			last = y;
		}
	});
});
