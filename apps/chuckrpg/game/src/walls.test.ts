import { readFileSync } from 'node:fs';
import { afterEach, expect, it } from 'vitest';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { GATES, HAMLET, floor, founded, shut, walls, type Stand } from './valley';
import { TABLES } from './worktables';

const plans = HAMLET.map(({ house }) => furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS] as Parameters<typeof goods>[0])));
plans.forEach((plan, i) => founded(i, plan));
afterEach(() => void (shut.gate = () => false));

it('a shut gate is a wall between who stand on its two sides, and an open one is none', () => {
	for (const { x, z } of GATES) {
		const [a, b] = [{ x: x - 0.7, z }, { x: x + 0.7, z }];
		expect(walls(a, b)).toBe(false);
		shut.gate = () => true;
		expect([walls(a, b), walls(b, a), walls(a, { x: x - 1.4, z })]).toEqual([true, true, false]);
		shut.gate = () => false;
	}
});

it('a rack is one, and not past its end', () => {
	const { x, z, w } = TABLES[0];
	expect(walls({ x: x - 0.7, z }, { x: x + 0.7, z })).toBe(true);
	expect(walls({ x: x - 0.7, z: z + w }, { x: x + 0.7, z: z + w })).toBe(false);
});

it('the walls of a house are some, but neither its doorways nor its floors are', () => {
	let [through, by] = [0, 0];
	for (const [i, { house, x, z, yaw }] of HAMLET.entries()) {
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		const put = (u: number, v: number, y: number) => ({ x: x + u * c + v * n, y, z: z - u * n + v * c });
		for (const [u, v, du, dv] of PLANS[house as keyof typeof PLANS].doors as number[][]) {
			by++;
			// From the ground before it to its floor.
			if (!walls(put(u + du * 0.7, v + dv * 0.7, floor(i) - 0.5), put(u - du * 0.7, v - dv * 0.7, floor(i)))) through++;
		}
		for (const [u, v, w, d, low] of plans[i].walls) {
			const [p, q] = w < d ? [w / 2 + 0.4, 0] : [0, d / 2 + 0.4];
			if (low < 0) expect(walls(put(u - p, v - q, floor(i)), put(u + p, v + q, floor(i)))).toBe(true);
		}
	}
	expect(through).toBe(by);
});
