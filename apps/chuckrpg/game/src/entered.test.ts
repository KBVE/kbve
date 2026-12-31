import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { entered } from './entered';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { HAMLET, floor, footing, founded, storey, buried, type Stand } from './valley';
import { Walker } from './walker';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));

type At = { x: number; y: number; z: number };
const CELL = 0.25;
const key = ({ x, y, z }: At) => [x, y, z].map((v) => Math.floor(v / CELL)).join();

/** Which of those places one walks out from under a house from, without a leap: up to its floor or out of it. */
function out(from: At[]): boolean[] {
	const places = new Map(from.map((at) => [key(at), at]));
	const [back, free] = [new Map<string, string[]>(), [] as string[]];
	// What is added on the way is come to as well.
	for (const [some, at] of places) {
		if (!buried(at)) {
			free.push(some);
			continue;
		}
		for (let way = 0; way < 8; way++) {
			const feet = new Walker(at.x, at.z, footing);
			feet.y = at.y;
			for (let t = 0; t < 12; t++) feet.step(1 / 120, Math.sin((way * Math.PI) / 4), Math.cos((way * Math.PI) / 4));
			const to = { x: feet.x, y: feet.y, z: feet.z };
			if (!places.has(key(to))) places.set(key(to), to);
			back.set(key(to), [...(back.get(key(to)) ?? []), some]);
		}
	}
	const gets = new Set(free);
	for (const some of gets) for (const was of back.get(some) ?? []) gets.add(was);
	return from.map((at) => gets.has(key(at)));
}

/** Every place 0.4 m apart in the outline of a house. */
function spots(i: number): { u: number; v: number; x: number; z: number }[] {
	const { x, z, yaw, w, d } = HAMLET[i].block;
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const all = [];
	for (let u = 0.1 - w / 2; u < w / 2; u += 0.4) for (let v = 0.1 - d / 2; v < d / 2; v += 0.4) all.push({ u, v, x: x + u * c + v * n, z: z - u * n + v * c });
	return all;
}

it.each(HAMLET.map(({ house }, i) => [house, i] as const))('whoever was in %s, %i, begins over its floor or walks out', (_, i) => {
	const at = spots(i);
	for (const y of [undefined, floor(i) - 1.11, floor(i)]) {
		const ends = at.map((spot) => entered(spot, y));
		const gets = out(ends);
		const tell = (k: number) => `${at[k].u.toFixed(1)},${at[k].v.toFixed(1)} up ${(ends[k].y - floor(i)).toFixed(2)}, ${Math.hypot(ends[k].x - at[k].x, ends[k].z - at[k].z).toFixed(1)} m off`;
		const tells = (is: (end: At, k: number) => boolean) => ends.flatMap((end, k) => (is(end, k) ? [tell(k)] : []));
		expect(tells((end, k) => buried(end) && !gets[k]), 'held').toEqual([]);
		expect(tells((end) => storey(end) !== floor(i)), 'beyond the house').toEqual([]);
		// Where its floor goes they are on that.
		expect(tells((end, k) => buried(end) && !buried({ ...at[k], y: footing.ground(at[k], 0, floor(i)) })), 'under the floor').toEqual([]);
	}
});

it('who was in the open under the upper floor of the merchants\' house stays there', () => {
	const i = HAMLET.findIndex(({ house }) => house === 'merchants_house_half_timber_a');
	const open = spots(i).filter(({ u, v }) => (u < -2.8 && u > -4 && v > 12) || (u > 2.8 && u < 4 && v > 12.4));
	expect(open.length).toBeGreaterThan(20);
	for (const { x, z } of open) {
		const y = footing.ground({ x, z }, 0, 0);
		expect(entered({ x, z })).toEqual({ x, y, z });
		const there = entered({ x, z }, y);
		expect([there.x, there.z, there.y - y < 0.45, buried(there)]).toEqual([x, z, true, true]);
	}
});
