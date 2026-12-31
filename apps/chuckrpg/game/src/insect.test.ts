import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { HIGH, ROAM, STANDS, fly, hatch, swat, swept, type Flight, type Mode } from './insect';

const hills = (x: number, z: number) => Math.sin(x * 0.3) * 0.8 + Math.cos(z * 0.2) * 0.5;
const seeded = (seed: number) => () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
const DT = 1 / 60;

function watch(f: Flight, seconds: number, random: () => number, threat?: Parameters<typeof fly>[4]) {
	const seen = new Set<Mode>();
	let [low, high, far] = [Infinity, -Infinity, 0];
	for (let t = 0; t < seconds; t += DT) {
		fly(f, DT, hills, random, threat);
		seen.add(f.mode);
		low = Math.min(low, f.y - hills(f.x, f.z));
		high = Math.max(high, f.y - hills(f.x, f.z));
		far = Math.max(far, Math.hypot(f.x - f.home.x, f.z - f.home.z));
	}
	return { seen, low, high, far };
}

describe('an insect', () => {
	it('gets up, flies about near home, lands and sits again, and never goes into the ground', () => {
		const random = seeded(4);
		const f = hatch(3, -2, hills, random);
		const { seen, low, high, far } = watch(f, 120, random);
		expect([...seen].sort()).toEqual(['fly', 'land', 'rise', 'sit']);
		expect(low).toBeGreaterThanOrEqual(STANDS - 1e-6);
		expect(high).toBeLessThan(HIGH[1] + 1);
		expect(far).toBeLessThan(ROAM * 1.5);
	});

	it('flies above the grass, and goes down into it only to land', () => {
		const random = seeded(11);
		const f = hatch(1, 1, hills, random);
		const [up, all] = [[0], [0]];
		for (let t = 0; t < 120; t += DT) {
			fly(f, DT, hills, random);
			if (f.mode !== 'fly') continue;
			all[0]++;
			if (f.y - hills(f.x, f.z) > 0.7) up[0]++;
		}
		expect(up[0] / all[0]).toBeGreaterThan(0.85);
	});

	it('sits on the ground, level where it is level', () => {
		const random = seeded(7);
		const f = hatch(0, 0, hills, random);
		fly(f, DT, hills, random);
		expect(f.mode).toBe('sit');
		expect(f.y).toBeCloseTo(hills(0, 0) + STANDS, 5);
		const g = hatch(0, 0, () => 2, random);
		fly(g, DT, () => 2, random);
		expect([g.bank, g.pitch]).toEqual([0, -0]);
	});

	it('sits along the slope it is on, nose up a rise and leaning to the higher side', () => {
		const random = seeded(3);
		const slope = (x: number, z: number) => z * 0.3 + x * 0.1;
		const f = hatch(0, 0, slope, random);
		f.yaw = 0;
		fly(f, DT, slope, random);
		expect(f.mode).toBe('sit');
		expect(f.pitch).toBeCloseTo(-Math.atan(0.3), 3);
		expect(f.bank).toBeCloseTo(Math.atan(0.1), 3);
	});

	it('turns away from what it flies into, and is kept out of it', () => {
		const random = seeded(5);
		const flat = () => 0;
		const f = hatch(0, 0, flat, random);
		Object.assign(f, { mode: 'fly', y: 1, to: { x: 6, y: 1, z: 0 } });
		const wall = (g: Flight) => (g.x > 2 ? ((g.x = 2), true) : false);
		let turned = false;
		for (let t = 0; t < 10; t += DT) {
			fly(f, DT, flat, random, null, wall);
			expect(f.x).toBeLessThanOrEqual(2);
			turned ||= f.to.x !== 6;
		}
		expect(turned).toBe(true);
	});

	it('gets up and away from whoever comes at it fast, and lets one who comes slowly nearer', () => {
		const random = seeded(9);
		const f = hatch(0, 0, hills, random);
		fly(f, DT, hills, random, { x: 2, z: 0, speed: 1 });
		expect(f.mode).toBe('sit');
		fly(f, DT, hills, random, { x: 2, z: 0, speed: 5 });
		expect(f.mode).toBe('rise');
		watch(f, 3, random, { x: 2, z: 0, speed: 5 });
		expect(f.x).toBeLessThan(-1.5);
	});

	it('leans into its turns and tips its nose down to go', () => {
		const random = seeded(2);
		const f = hatch(0, 0, () => 0, random);
		Object.assign(f, { mode: 'fly', y: 1, vx: 0, vz: SPEED_START, yaw: 0, to: { x: 4, y: 1, z: 0 } });
		let most = 0;
		for (let i = 0; i < 30; i++) {
			fly(f, DT, () => 0, () => 0.99);
			most = Math.max(most, Math.abs(f.bank));
		}
		expect(most).toBeGreaterThan(0.05);
		expect(f.pitch).toBeGreaterThan(0);
	});

	it('comes close to what it is drawn to and stays, though the player stands by, but not if they come at it fast', () => {
		const random = seeded(4);
		const flat = () => 0;
		const f = hatch(3, 0, flat, random);
		Object.assign(f, { mode: 'fly', y: 1.2, drawn: true });
		const mark = { x: 0, y: 1.5, z: 0.5 };
		let close = 0;
		for (let t = 0; t < 8; t += DT) {
			f.to = { ...mark };
			fly(f, DT, flat, random, { x: 0, z: 0, speed: 0.5 });
			if (t > 4 && Math.hypot(f.x - mark.x, f.y - mark.y, f.z - mark.z) < 0.1) close++;
		}
		expect(f.drawn).toBe(true);
		expect(close * DT).toBeGreaterThan(3.5);
		fly(f, DT, flat, random, { x: 0, z: 0, speed: 4 });
		expect(f.drawn).toBe(false);
	});

	it('sets down on a flower when there is one, and sits as high as its head', () => {
		const random = seeded(6);
		const flat = () => 0;
		const f = hatch(0, 0, flat, random);
		Object.assign(f, { mode: 'fly', y: 1, to: { x: 1, y: 1, z: 0 } });
		const flower = (x: number, z: number) => ({ x: x + 0.1, z, high: 0.3 });
		for (let t = 0; t < 30 && !(f.mode === 'sit' && f.seat > 0); t += DT) fly(f, DT, flat, () => 0.1, null, null, flower);
		expect(f.mode).toBe('sit');
		expect(f.seat).toBeCloseTo(0.3, 2);
		fly(f, DT, flat, random);
		expect(f.y).toBeCloseTo(0.3 + STANDS, 2);
	});

	it('falls when swatted, tumbling, and lies on its back where it lands', () => {
		const random = seeded(8);
		const f = hatch(0, 0, hills, random);
		Object.assign(f, { mode: 'fly', y: hills(0, 0) + 1.4 });
		swat(f, { x: 1, z: 0 });
		let turned = 0;
		for (let t = 0; t < 3; t += DT) {
			const was = f.bank;
			fly(f, DT, hills, random, { x: f.x + 0.5, z: f.z, speed: 9 });
			turned += Math.abs(f.bank - was);
		}
		expect(f.mode).toBe('dead');
		expect(f.y).toBeCloseTo(hills(f.x, f.z) + STANDS, 5);
		expect(f.x).toBeGreaterThan(0.2);
		expect(turned).toBeGreaterThan(Math.PI);
		expect(Math.abs(f.bank - Math.PI * 0.85)).toBeLessThan(0.05);
		expect([f.vx, f.vz]).toEqual([0, 0]);
	});

	it('is swatted by a blade that sweeps through it, and not by one that passes by', () => {
		const eye = new Vector3(0, 1.6, 0);
		const blade = (x: number) => ({ base: new Vector3(x, 1.5, -0.4), tip: new Vector3(x, 1.4, -1.2) });
		const bee = { x: 0, y: 1.42, z: -1 };
		expect(swept(eye, blade(-0.6), blade(0.6), bee, 0.1, 1.6)).toBe(true);
		expect(swept(eye, blade(0.3), blade(0.9), bee, 0.1, 1.6)).toBe(false);
		expect(swept(eye, blade(-0.6), blade(0.6), { ...bee, y: 0.4 }, 0.1, 1.6)).toBe(false);
	});
});

const SPEED_START = 1.4;

it('one that sits feels for the ground once and not in every frame, and again before long', () => {
	let times = 0;
	const f = Object.assign(hatch(2, 3, hills, () => 0.5), { sits: 60, t: 0 });
	const felt = (x: number, z: number) => (times++, hills(x, z));
	for (let i = 0; i < 50; i++) fly(f, DT, felt, () => 0.5);
	expect(times).toBe(5);
	expect(f.y).toBeCloseTo(hills(2, 3) + STANDS);
	expect(f.pitch).not.toBe(0);
	for (let i = 0; i < 50; i++) fly(f, DT, felt, () => 0.5);
	expect(times).toBe(10);
});
