import { describe, expect, it } from 'vitest';
import { dice } from './dungeon';
import { SHY, along, depart, live, robin, roosting, type Home, type Land, type Robin } from './bird';

const seeded = (seed: number) => {
	const d = dice(seed);
	return () => d(4096) / 4096;
};
const flat: Land = { ground: () => 0, free: () => true, goal: (from, threat) => ({ x: (threat ?? from).x + 15, y: 0, z: (threat ?? from).z }), way: (_, home) => home };
const run = (b: Robin, seconds: number, land = flat, threat: Parameters<typeof live>[4] = null, seen: (b: Robin) => void = () => {}, random = seeded(5)) => {
	for (let t = 0; t < seconds; t += 1 / 60) {
		if (!live(b, 1 / 60, land, random, threat)) return false;
		seen(b);
	}
	return true;
};

describe('a robin', () => {
	it('hops about on its own, and never through the ground', () => {
		const b = robin({ x: 0, y: 0, z: 0 }, seeded(1));
		const modes = new Set<string>();
		run(b, 60, flat, null, (r) => {
			modes.add(r.mode);
			expect(r.y).toBeGreaterThanOrEqual(0);
			if (r.mode === 'hop') expect(r.y).toBeLessThan(0.05);
		});
		expect(modes).toContain('hop');
		expect(Math.hypot(b.x, b.z)).toBeGreaterThan(0.1);
	});

	it('lets a walker nearer than one who runs', () => {
		const at = (far: number, speed: number) => {
			const b = { ...robin({ x: 0, y: 0, z: 0 }, seeded(2)), waits: 99 };
			run(b, 0.1, flat, { x: far, z: 0, speed });
			return b.mode;
		};
		expect(at((SHY.slow + SHY.fast) / 2, 1)).toBe('stand');
		expect(at((SHY.slow + SHY.fast) / 2, 5)).toBe('fly');
		expect(at(SHY.slow - 0.5, 1)).toBe('fly');
	});

	it('comes down where it set out for, without a jump on the way', () => {
		const b = robin({ x: 0, y: 0, z: 0 }, seeded(3));
		depart(b, { x: 12, y: 1, z: 4 }, false, seeded(4));
		let [x, y, z] = [b.x, b.y, b.z];
		let landed: [number, number, number] | null = null;
		run(b, 8, { ...flat, ground: (gx) => (gx > 6 ? 1 : 0) }, null, (r) => {
			expect(Math.hypot(r.x - x, r.y - y, r.z - z)).toBeLessThan(0.35);
			[x, y, z] = [r.x, r.y, r.z];
			if (r.mode !== 'fly') landed ??= [r.x, r.y, r.z];
		});
		expect(landed).not.toBeNull();
		[12, 1, 4].forEach((v, i) => expect(landed![i]).toBeCloseTo(v, 3));
	});

	it('flies over the straight line between two places', () => {
		const trip = { from: { x: 0, y: 0, z: 0 }, to: { x: 10, y: 0, z: 0 }, high: 2, wide: 1, long: 2, t: 0 };
		expect(along(trip, 0.5).y).toBeCloseTo(2);
		expect(along(trip, 1).x).toBeCloseTo(10);
	});

	it('does not hop into what it cannot stand in', () => {
		const b = robin({ x: 0, y: 0, z: 0 }, seeded(6));
		const wall: Land = { ...flat, free: (x) => x < 0.2, goal: () => ({ x: 0, y: 0, z: 0 }) };
		run(b, 60, wall, null, (r) => r.mode !== 'fly' && expect(r.x).toBeLessThan(0.2));
	});

	it('is gone at the end of its last flight', () => {
		const b = { ...robin({ x: 0, y: 0, z: 0 }, seeded(7)), leaves: true };
		expect(run(b, 10)).toBe(false);
	});

	const home: Home = { x: 6, y: 1.4, z: 2, yaw: 1, out: { x: 1, z: 0 } };
	it('flies to its nest for the night, sleeps there, and comes down when it is light', () => {
		const b = { ...robin({ x: 0, y: 0, z: 0 }, seeded(8)), home: home as Home | null };
		run(b, 30);
		expect([b.mode, b.x, b.y, b.z, b.sleeps]).toEqual(['roost', 6, 1.4, 2, 1]);
		expect(b.yaw).toBeCloseTo(1, 3);
		b.home = null;
		run(b, 8, flat, null, (r) => r.mode === 'roost' && expect(r.y).toBe(1.4));
		expect(b.mode).not.toBe('roost');
		run(b, 12);
		expect(b.y).toBeLessThan(2);
	});

	it('does not fall out of a nest it reaches as it gets light', () => {
		const b = { ...robin({ x: 0, y: 0, z: 0 }, seeded(8)), home: home as Home | null };
		while (b.mode !== 'fly') run(b, 1 / 60);
		b.home = null;
		while (b.mode === 'fly') run(b, 1 / 60);
		expect([b.mode, b.y]).toEqual(['roost', 1.4]);
	});

	it('sleeps on while someone walks up, and is off when they run, but comes back', () => {
		const b = roosting(home, seeded(9));
		run(b, 5, flat, { x: 5, z: 2, speed: 1.5 });
		expect([b.mode, b.sleeps]).toEqual(['roost', 1]);
		run(b, 0.1, flat, { x: 3, z: 2, speed: 5 });
		expect(b.mode).toBe('fly');
		run(b, 40);
		expect(b.mode).toBe('roost');
	});
});
