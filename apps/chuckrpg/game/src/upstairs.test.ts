import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import type { Game } from './game';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { Pack } from './pack';
import { keep, read, write, type Save } from './save';
import { HAMLET, floor, footing, founded, ground, type Stand } from './valley';
import { RADIUS, Walker, beside, stood } from './walker';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));

/** The houses with an upper floor. */
const LOFTY = HAMLET.flatMap(({ house }, i) => (PLANS[house as keyof typeof PLANS].levels.length > 1 ? [[house, i] as const] : []));

/** Where there is room to stand upstairs in a house, and how high that is. */
function above(i: number): { x: number; y: number; z: number }[] {
	const { house, x, z, yaw } = HAMLET[i];
	const { w, d, levels } = PLANS[house as keyof typeof PLANS];
	const up = floor(i) + levels[1];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const all = [];
	for (let u = -w / 2; u < w / 2; u += 0.7)
		for (let v = -d / 2; v < d / 2; v += 0.7) {
			const at = { x: x + u * c + v * n, z: z - u * n + v * c };
			// Feet step up onto what is low enough.
			let y = up;
			for (let k = 0; k < 9; k++) y = footing.ground(at, 0, y);
			const to = { ...at };
			footing.collide(to, RADIUS, y);
			if (y > up - 0.1 && Math.hypot(to.x - at.x, to.z - at.z) < 1e-6) all.push({ ...at, y });
		}
	return all;
}

/** What a save made there says of it, once it was written and read. */
function saved(feet: { x: number; y: number; z: number }, due: Game['due'] = null): NonNullable<Save['outside']>['at'] {
	const all = new Map<string, string>();
	const store = { getItem: (k: string) => all.get(k) ?? null, setItem: (k: string, v: string) => void all.set(k, v), removeItem: (k: string) => void all.delete(k) };
	const lies = { dropped: [] };
	const game = {
		seed: 3, outside: true, hours: 1, quick: [], tipped: { of: 'poison', arrows: 0 }, found: new Set(), pins: {}, lairs: new Map(), pack: new Pack(), skills: { xp: {} }, life: { now: 1 }, energy: { now: 1 }, mana: { now: 1 },
		me: { yaw: 1 }, feet, due, warren: { start: { x: 0, z: 0 }, keep: () => ({}) }, walked: { kept: {} }, trod: { kept: '' }, lies: { dungeon: lies, valley: lies }, keeps: [],
	} as unknown as Game;
	expect(write(keep(game), 0, store)).toBe(true);
	return read(0, store)!.outside!.at;
}

it('a save has one who waits for the floors of a house as high as they were', () => {
	const at = { x: 1, y: 6.5, z: 2 };
	expect(saved({ ...at, y: 3 }, at)).toEqual({ ...at, yaw: 1 });
});

it('there are three kinds of house with an upper floor', () => {
	expect([...new Set(LOFTY.map(([house]) => house))].sort()).toEqual(['house_full_timber_a', 'inn', 'merchants_house_half_timber_a']);
});

it.each(LOFTY)('who leaves upstairs in %s comes back there, with who goes with them, and can walk off', (house, i) => {
	const spots = above(i);
	expect(spots.length).toBeGreaterThan(20);
	for (const spot of spots) {
		const at = saved(spot)!;
		expect(at).toEqual({ ...spot, yaw: 1 });
		const y = stood(footing, at, at.y);
		expect(y, `${house} ${JSON.stringify(spot)}`).toBeCloseTo(spot.y, 5);
		const gets = Array.from({ length: 8 }, (_, way) => {
			const feet = new Walker(at.x, at.z, footing);
			feet.y = y;
			for (let t = 0; t < 60; t++) feet.step(1 / 60, Math.sin((way * Math.PI) / 4), Math.cos((way * Math.PI) / 4));
			return Math.hypot(feet.x - at.x, feet.z - at.z);
		});
		expect(Math.max(...gets), `${house} ${JSON.stringify(spot)}`).toBeGreaterThan(1);
	}
	const level = (at: { x: number; z: number }, y: number) => stood(footing, at, y);
	const near = spots.filter((at) => [true, false].every((right) => Math.abs(level(beside(footing, at, 1, right), at.y) - at.y) < 0.5));
	expect(near.length / spots.length).toBeGreaterThan(0.9);
});

it.each(LOFTY)('a height in %s without a floor is the nearest floor below, or the ground', (house, i) => {
	for (const { x, y, z } of above(i)) {
		const under = stood(footing, { x, z });
		expect(under, 'an old save').toBe(footing.ground({ x, z }, 0, 0));
		expect(under).toBeLessThan(y - 2);
		expect(stood(footing, { x, z }, y + 0.6)).toBeGreaterThanOrEqual(y);
		expect(stood(footing, { x, z }, y - 0.6), `${house} ${x},${z}`).toBeLessThan(y);
		for (const odd of [-1e9, NaN, null, 'up', undefined]) expect(stood(footing, { x, z }, odd)).toBe(under);
	}
});

it('a height in the open air is the ground', () => {
	const at = { x: 13, z: 40 };
	for (const y of [3, 40, 1e9]) expect(stood(footing, at, ground(at) + y)).toBe(footing.ground(at, 0, 0));
});

it.each(LOFTY.slice(0, 3))('who leaves on whatever there is to stand on upstairs in %s gets off it once they are back', (house, i) => {
	const up = floor(i) + PLANS[house as keyof typeof PLANS].levels[1];
	const left: { x: number; y: number; z: number }[] = [];
	const leaps = (from: { x: number; y: number; z: number }, n: number, ticks: number, on: (feet: Walker, t: number) => boolean | void) => {
		const feet = new Walker(from.x, from.z, footing);
		feet.y = from.y;
		for (let t = 0; t < ticks; t++) {
			const way = (n * 7 + Math.floor(t / 40) * 13) * 2.4;
			if (t % 80 === 10) feet.jump();
			feet.step(1 / 60, Math.sin(way), Math.cos(way));
			if (on(feet, t)) return;
		}
	};
	above(i).filter((_, n) => n % 4 === 0).forEach((spot, n) => leaps(spot, n, 1800, ({ grounded, x, y, z }, t) => void (t % 200 === 199 && grounded && y > up - 0.2 && left.push({ x, y, z }))));
	expect(left.filter(({ y }) => y > up + 0.3).length).toBeGreaterThan(5);
	left.forEach((at, n) => {
		const y = stood(footing, at, at.y);
		expect(y).toBeCloseTo(at.y, 5);
		let far = 0;
		leaps({ ...at, y }, n, 3600, (feet) => (far = Math.max(far, Math.hypot(feet.x - at.x, feet.z - at.z))) > 1.2);
		expect(far, `${house} ${JSON.stringify(at)}`).toBeGreaterThan(1.2);
	});
});
