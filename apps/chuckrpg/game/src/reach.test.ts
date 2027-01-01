import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { whole } from './search';
import type { Stand } from './valley';

const looked = vi.hoisted(() => ({ at: 0 }));
vi.mock('./valley', async (real) => {
	const valley = await real<typeof import('./valley')>();
	const counts = <A extends unknown[], T>(of: (...a: A) => T) => (...a: A) => (looked.at++, of(...a));
	return { ...valley, built: counts(valley.built), walls: counts(valley.walls) };
});
const { seekReach, unknown } = await import('./horse');
const { GATES, HAMLET, LAMPS, built, founded, shut, walls } = await import('./valley');
const { TABLES } = await import('./worktables');

type Spot = { x: number; z: number };

/** How many places a step of a search may look at: what makes up `GOES`, and the last cell's neighbours. */
const MOST = 24;

const most = (from: Spot, to: Spot) => {
	let most = 0;
	unknown();
	const search = seekReach(from, to);
	for (let done = false; !done; ) {
		looked.at = 0;
		done = !!search.next().done;
		most = Math.max(most, looked.at);
	}
	return most;
};

it('no step of a search for whoever stands by a house or in it looks at many places', () => {
	for (const { block: b } of HAMLET)
		for (const off of [-0.5, 0.6, 1.7])
			for (const [u, v] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
				const [p, q] = [u * (b.w / 2 + off), v * (b.d / 2 + off)];
				const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
				expect(most({ x: b.x + 14, z: b.z + 6 }, { x: b.x + p * c + q * n, z: b.z - p * n + q * c })).toBeLessThanOrEqual(MOST);
			}
}, 60000);

/** Pairs on two sides of a box where one can stand, `out` off it and `on` along it. */
function* across({ x, z, yaw, w, d }: Spot & { yaw: number; w: number; d: number }): Generator<[Spot, Spot]> {
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const put = (u: number, v: number) => ({ x: x + u * c + v * n, z: z - u * n + v * c });
	const stands = (p: Spot) => {
		const at = { ...p };
		built(at, 0.3);
		return at.x === p.x && at.z === p.z;
	};
	for (const out of [0.4, 0.8, 1.6])
		for (const on of [-0.4, 0, 0.4]) {
			const [u, v] = [w / 2 + out, d / 2 + out];
			for (const [a, b] of [[put(-u, on * d), put(u, on * d)], [put(on * w, -v), put(on * w, v)]]) if (stands(a) && stands(b)) yield* [[a, b], [b, a]] as [Spot, Spot][];
		}
}
const cell = ({ x, z }: Spot) => `${Math.floor(x / 2)} ${Math.floor(z / 2)}`;
/** The way between two, no part of which leads through a wall. */
function goes(from: Spot, to: Spot): Spot[] | null {
	const way = whole(seekReach(from, to));
	for (const [k, p] of way?.entries() ?? []) expect(walls(k ? way![k - 1] : from, p), JSON.stringify([from, to, way])).toBe(false);
	return way;
}

it('goes round what is built between two, also in one cell', () => {
	let same = 0;
	for (const box of [...TABLES, ...LAMPS.map((l) => ({ ...l, w: 0.4, d: 0.4 }))])
		for (const [from, to] of across(box)) {
			expect(walls(from, to)).toBe(true);
			same += +(cell(from) === cell(to));
			const end = goes(from, to)?.at(-1);
			// The grid shuts some in between a lamp and a house, but none of those in one cell.
			if (cell(from) === cell(to)) expect(end, JSON.stringify([from, to])).toBeDefined();
			if (end) expect(Math.hypot(end.x - to.x, end.z - to.z) < 1.55 && !walls(end, to), JSON.stringify([from, to])).toBe(true);
			expect(most(from, to)).toBeLessThanOrEqual(MOST);
		}
	expect(same).toBeGreaterThan(20);
}, 60000);

it('leads through no wall of a house, but in at its doorways, and round a shut gate or not at all', () => {
	const plans = HAMLET.map(({ house }) => furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS] as Parameters<typeof goods>[0])));
	plans.forEach((plan, i) => founded(i, plan));
	let [ways, walled] = [0, 0];
	const through: boolean[] = [];
	for (const [i, { house, x, z, yaw }] of HAMLET.entries()) {
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		const put = (u: number, v: number) => ({ x: x + u * c + v * n, z: z - u * n + v * c });
		for (const [u, v, w, d, low] of plans[i].walls) if (low < 0 && !(walled++ % 9)) for (const [from, to] of across({ ...put(u, v), yaw, w, d })) ways += +!!goes(from, to);
		for (const [u, v, du, dv] of PLANS[house as keyof typeof PLANS].doors as number[][]) {
			const [from, to] = [put(u + du * 0.7, v + dv * 0.7), put(u - du * 0.7, v - dv * 0.7)];
			if (!walls(from, to)) through.push(!!goes(from, to));
		}
	}
	expect(ways).toBeGreaterThan(200);
	expect(through.filter(Boolean).length / through.length).toBeGreaterThan(0.9);
	shut.gate = () => true;
	for (const { x, z } of GATES) for (const off of [0.4, 0.7, 1.2]) for (const side of [-off, off]) goes({ x: x - side, z }, { x: x + side, z });
	shut.gate = () => false;
}, 60000);
