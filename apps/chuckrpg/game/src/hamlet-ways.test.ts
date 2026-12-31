import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import PLANS from './houses.json';
import { HAMLET, floor, footing, founded, ground, standing, type Stand } from './valley';
import { furnished, goods } from './household';
import { GIRTH } from './foe';
import { Ways } from './ways';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));

type Spot = { x: number; z: number };
const place = (i: number, u: number, v: number): Spot => {
	const { x, z, yaw } = HAMLET[i];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	return { x: x + u * c + v * n, z: z - u * n + v * c };
};

/** Walks as an ally does, by the ways and held back by what is built, and says whether it got there. */
function walks(from: Spot, to: Spot, y: number): boolean {
	const middle = { x: (from.x + to.x) / 2, z: (from.z + to.z) / 2 };
	const ways = new Ways({ open: () => true, props: () => [], swung: () => 0 });
	const at = { ...from };
	const who = {};
	for (let t = 0; t < 30 * 30; t++) {
		if (Math.hypot(to.x - at.x, to.z - at.z) < 0.7) return true;
		ways.update(1 / 30, middle, () => standing(middle, y));
		const way = ways.way(who, 1 / 30, at, to);
		if (!way) return false;
		[at.x, at.z] = [at.x + (way.x * 2) / 30, at.z + (way.z * 2) / 30];
		footing.collide(at, GIRTH, y);
		y = footing.ground(at, GIRTH, y);
	}
	return false;
}

it('an ally walks in at a house door and out again, and round it from behind', () => {
	HAMLET.forEach((h, i) => {
		const plan = PLANS[h.house as keyof typeof PLANS];
		if (!plan.doors.length) return;
		const [u, v, du, dv] = [...plan.doors].sort((a, b) => b[4] - a[4])[0];
		const inside = place(i, u - du * 2, v - dv * 2);
		const outside = place(i, u + du * 3, v + dv * 3);
		const behind = place(i, u - du * Math.min(plan.d + 4, 20), v - dv * Math.min(plan.d + 4, 20));
		const [indoors, out, back] = [floor(i) + 0.02, ground(outside) + 0.02, ground(behind) + 0.02];
		expect([walks(outside, inside, out), walks(inside, outside, indoors), walks(behind, inside, back), walks(inside, behind, indoors)], h.house).toEqual([true, true, true, true]);
	});
});
