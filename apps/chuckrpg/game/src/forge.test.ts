import { expect, it } from 'vitest';
import { BAR, BED, BELLOWS, embers, lid, rib, stand, tongs } from './forge';
import { FOLK, WORKS, apart, place, post, task } from './folk';
import { GIRTH } from './foe';
import { lifted } from './systems/forge';
import { footing, ground } from './valley';

const smith = FOLK.find((v) => v.row === 'smith')!;

it('the smith has turns at the anvil and at the bellows while there is work, each where a body fits', () => {
	const all = new Set<string>();
	for (let h = 0; h < 24; h += 0.25) {
		const to = post(smith, h);
		if (task(smith, h) !== 'work') continue;
		all.add(to.works!);
		const at = { x: to.x, z: to.z };
		footing.collide(at, GIRTH, ground(to) + 0.02);
		expect(apart(at, to), `${to.works}`).toBeLessThan(0.05);
	}
	expect([...all].sort()).toEqual(['anvil', 'bellows']);
});

it('a hammer goes up, stays, and is down before the blow is over', () => {
	expect([0, 0.55, 0.7, 0.99].map(lifted)).toEqual([0, 1, 0, 0]);
	for (let t = 0; t < 1; t += 0.01) expect(Math.abs(lifted(t + 0.01) - lifted(t))).toBeLessThan(0.25);
});

it('the embers lie within the ring of the forge, and the bellows stand on the ground and end short of the smith', () => {
	const bounds = (g: ReturnType<typeof stand>) => (g.computeBoundingBox(), g.boundingBox!);
	expect(bounds(embers()).max.x).toBeLessThan(BED.r + 0.1);
	expect(bounds(stand()).min.y).toBeCloseTo(-BELLOWS.high, 1);
	for (const g of [lid(), rib(), tongs()]) expect(bounds(g).isEmpty()).toBe(false);
	const { bellows, house } = WORKS;
	const bar = place(house, bellows.u + BAR.x, bellows.v);
	expect(apart(bar, place(house, bellows.stands.u, bellows.stands.v))).toBeLessThan(0.75);
	expect(ground(bar)).toBeGreaterThan(0);
});
