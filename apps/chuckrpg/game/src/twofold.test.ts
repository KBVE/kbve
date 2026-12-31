import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { HAMLET, floor, footing, founded, type Stand } from './valley';
import { RADIUS, Walker } from './walker';

type At = { x: number; y: number; z: number };
const plans = HAMLET.map(({ house }) => furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS])));
plans.forEach((plan, i) => founded(i, plan));

/** How near the sheets of an outer wall are on both sides of one between them, how much further on is outdoors, and how far along they go on, which no doorway's do, in metres. */
const [NEAR, BEYOND, LONG] = [0.6, 1.2, 1];
/** Where a place is by a house's own measures. */
const own = (i: number, { x, y, z }: At): [number, number, number] => {
	const { x: hx, z: hz, yaw } = HAMLET[i];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	return [(x - hx) * c - (z - hz) * n, y - floor(i), (x - hx) * n + (z - hz) * c];
};
/** Whether a place by a house's own measures is between the two sheets of an outer wall. */
function twofold(i: number, place: readonly number[]): boolean {
	const { walls, x, z, nx, nz, cell, indoors } = plans[i];
	const y = place[1];
	const stood = walls.filter((w) => y >= w[4] && y <= w[5]);
	const shut = Buffer.from(indoors!, 'base64');
	const within = (u: number, v: number) => {
		const [p, q] = [Math.floor((u - x) / cell), Math.floor((v - z) / cell)];
		return p >= 0 && q >= 0 && p < nx && q < nz && shut[q * nx + p] === 1;
	};
	return [0, 2].some((axis) => {
		const [a, b] = axis ? [1, 0] : [0, 1];
		const [here, along] = [place[axis], place[2 - axis]];
		const near = (way: number) => [-LONG, 0, LONG].every((on) => stood.some((w) => Math.abs(w[b] - along - on) < w[b + 2] / 2 && (w[a] - here) * way > 0 && (w[a] - here) * way - w[a + 2] / 2 < NEAR));
		const out = (way: number) => (axis ? !within(along, here + way * BEYOND) : !within(here + way * BEYOND, along));
		return near(1) && near(-1) && (out(1) || out(-1));
	});
}
const between = (i: number, at: At) => twofold(i, own(i, at));

/** How near a place between two sheets one is looked for, in metres, and how many squares there are to a metre. */
const [ABOUT, FINE] = [1.5, 5];
/** The squares of house `i` near a place between two sheets on any storey. */
function narrows(i: number): Set<string> {
	const { x, z, nx, nz, cell } = plans[i];
	const near = new Set<string>();
	const far = Math.ceil(ABOUT * FINE);
	for (const level of PLANS[HAMLET[i].house as keyof typeof PLANS].levels)
		for (const up of [0.1, 1, 2])
			for (let p = Math.floor(x * FINE); p < (x + nx * cell) * FINE; p++)
				for (let q = Math.floor(z * FINE); q < (z + nz * cell) * FINE; q++)
					if (twofold(i, [p / FINE, level + up, q / FINE]))
						for (let a = -far; a <= far; a++) for (let b = -far; b <= far; b++) near.add(`${p + a},${q + b}`);
	return near;
}

/** Every place in the squares of `near` one comes to on foot from the floors of house `i`, pressing on and slowly, off edges too. */
function reached(i: number, near: Set<string>): At[] {
	const { block: b, house } = HAMLET[i];
	const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
	const seen = new Set<string>();
	const all: At[] = [];
	const add = ({ x, y, z }: At) => {
		const key = [x / 0.2, y / 0.4, z / 0.2].map(Math.round).join();
		if (seen.has(key) || Math.hypot(x - b.x, z - b.z) > Math.hypot(b.w, b.d) / 2 + 1) return;
		const [u, , v] = own(i, { x, y, z });
		if (!near.has(`${Math.round(u * FINE)},${Math.round(v * FINE)}`)) return;
		seen.add(key);
		all.push({ x, y, z });
	};
	for (const level of PLANS[house as keyof typeof PLANS].levels)
		for (let u = 0.5 - b.w / 2; u < b.w / 2; u++)
			for (let v = 0.5 - b.d / 2; v < b.d / 2; v++) {
				const at = { x: b.x + u * c + v * n, y: 0, z: b.z - u * n + v * c };
				at.y = footing.ground(at, 0, floor(i) + level + 0.4);
				const free = { x: at.x, z: at.z };
				footing.collide(free, RADIUS, at.y);
				if (Math.abs(at.y - floor(i) - level) < 0.5 && Math.hypot(free.x - at.x, free.z - at.z) < 1e-3 && !between(i, at)) add(at);
			}
	for (const at of all)
		for (const [pace, ways, ticks] of [[1, 16, 8], [0.25, 8, 16]])
			for (let way = 0; way < ways; way++) {
				const feet = new Walker(at.x, at.z, footing);
				feet.y = at.y;
				const [dx, dz] = [Math.sin((way * 2 * Math.PI) / ways) * pace, Math.cos((way * 2 * Math.PI) / ways) * pace];
				for (let t = 0; t < ticks || (t < 90 && !feet.grounded); t++) feet.step(1 / 60, dx, dz);
				if (feet.grounded) add(feet);
			}
	return all;
}

it.each(HAMLET.map(({ house }, i) => [house, i] as const))('nobody gets between the sheets of a wall of %s, %i, on foot', (_, i) => {
	const near = narrows(i);
	if (HAMLET[i].house === 'merchants_house_half_timber_a') expect(near.size).toBeGreaterThan(1000);
	const all = reached(i, near);
	if (near.size > 1000) expect(all.length).toBeGreaterThan(100);
	const tell = (at: At) => own(i, at).map((v, k) => (v - (k === 0 ? PLANS[HAMLET[i].house].x : k === 2 ? PLANS[HAMLET[i].house].z : 0)).toFixed(1)).join();
	expect(all.filter((at) => between(i, at)).map(tell)).toEqual([]);
}, 120_000);

it('leaves no gap between a wall and the one over it, for feet to be in', () => {
	const gaps = plans.flatMap(({ walls }, i) =>
		walls.flatMap(([x, z, w, d, low, high]) =>
			walls
				// The leavings of rounding are no overlap.
				.filter((o) => o[4] > low && o[4] > high + 0.01 && Math.abs(o[0] - x) < (o[2] + w) / 2 - 0.05 && Math.abs(o[1] - z) < (o[3] + d) / 2 - 0.05)
				.map((o) => `${HAMLET[i].house} ${x},${z}: ${high} to ${o[4]}`),
		),
	);
	expect([...new Set(gaps)]).toEqual([]);
});
