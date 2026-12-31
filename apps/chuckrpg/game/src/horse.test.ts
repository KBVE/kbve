import { describe, expect, it } from 'vitest';
import { GIRTH, HEALTH, HERD, COATS, HITCH, SULKS, again, recolour, dyed, ahead, clear, fare, kept, learns, path, foal, leave, tied, wound, graze, home, post, saddled, seekPath, unhoused, unknown, type Horse } from './horse';
import { ALTAR, HAMLET, LAMPS, road, woods } from './valley';

const seeded = (n: number) => () => ((n = (n * 1103515245 + 12345) % 2147483648) / 2147483648);
const far = { x: 1e4, z: 1e4, speed: 0 };

it.each([Infinity, -Infinity, NaN])('nobody goes straight to a place that is at %d, or from one', (far) => {
	const here = { x: 0, z: 40 };
	for (const there of [{ x: far, z: 1 }, { x: 1, z: far }, { x: far, z: NaN }]) expect([clear(here, there), clear(there, here)]).toEqual([false, false]);
});

describe('the herd', () => {
	it('keeps an open meadow off the road, a walk from the altar', () => {
		const from = Math.hypot(home.x - ALTAR.x, home.z - ALTAR.z);
		expect(from).toBeGreaterThan(20);
		expect(from).toBeLessThan(52);
		expect(Math.abs(home.x - road(home.z))).toBeGreaterThan(8);
		for (const t of woods()) expect(Math.hypot(t.x - home.x, t.z - home.z)).toBeGreaterThan(2);
	});

	it('grazes and wanders near home when left alone', () => {
		const random = seeded(3);
		const herd = Array.from({ length: HERD }, (_, i) => foal(i, random));
		const gaits = new Set<string>();
		for (let t = 0; t < 600; t += 0.1)
			for (const h of herd) {
				graze(h, 0.1, home, far, random);
				gaits.add(h.gait);
				expect(Math.hypot(h.x - home.x, h.z - home.z)).toBeLessThan(16);
			}
		expect(gaits.has('Eat') && gaits.has('Walk')).toBe(true);
		expect(gaits.has('Gallop')).toBe(false);
	});

	it('bolts from someone running at it, and outruns them', () => {
		const random = seeded(7);
		const h: Horse = { x: home.x, z: home.z, yaw: 0, gait: 'Eat', to: null, until: 99, clock: 0, health: HEALTH };
		const me = { x: home.x - 12, z: home.z, speed: 3.2 };
		graze(h, 0.1, home, me, random);
		expect(h.gait).toBe('Gallop');
		for (let t = 0; t < 4; t += 0.1) {
			const way = Math.atan2(h.x - me.x, h.z - me.z);
			me.x += Math.sin(way) * 3.2 * 0.1;
			me.z += Math.cos(way) * 3.2 * 0.1;
			graze(h, 0.1, home, me, random);
		}
		expect(Math.hypot(h.x - me.x, h.z - me.z)).toBeGreaterThan(12);
	});

	it('keeps the saddled one near its post by the altar, calm when someone runs up to it', () => {
		const random = seeded(5);
		const h = saddled(random);
		expect(Math.hypot(post.x - ALTAR.x, post.z - ALTAR.z)).toBeLessThan(12.5);
		for (const t of woods()) expect(Math.hypot(t.x - post.x, t.z - post.z)).toBeGreaterThan(1.2);
		for (let t = 0; t < 300; t += 0.1) {
			graze(h, 0.1, home, { x: h.x + 1.5, z: h.z, speed: 3.2 }, random);
			expect(h.gait).not.toBe('Gallop');
			expect(Math.hypot(h.x - post.x, h.z - post.z)).toBeLessThan(4);
		}
	});

	it('sees a house in its way, and gives up walking into one rather than pressing on', () => {
		const { block: b } = HAMLET[0];
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const side = (k: number) => ({ x: b.x + k * (b.w / 2 + 3) * c, z: b.z - k * (b.w / 2 + 3) * n });
		expect(clear(side(-1), side(1))).toBe(false);
		expect(clear(side(1), { x: side(1).x + 2 * c, z: side(1).z - 2 * n })).toBe(true);
		const h: Horse = { ...side(-1), yaw: 0, gait: 'Walk', to: side(1), until: 0, clock: 0, health: HEALTH };
		const stuck = { x: h.x, z: h.z };
		for (let t = 0; t < 4 && h.to; t += 0.1) {
			graze(h, 0.1, home, far, seeded(2));
			[h.x, h.z] = [stuck.x, stuck.z];
		}
		expect(h.to === null || clear(h, h.to)).toBe(true);
	});

	it('does not mind someone walking slowly past at a distance', () => {
		const h: Horse = { x: home.x, z: home.z, yaw: 0, gait: 'Eat', to: null, until: 99, clock: 0, health: HEALTH };
		graze(h, 0.1, home, { x: home.x + 9, z: home.z, speed: 1 }, seeded(1));
		expect(h.gait).toBe('Eat');
		expect(GIRTH).toBeGreaterThan(0);
	});

	it('runs from a wound, saddled or not, all the way, and lies down at the last', () => {
		const h = saddled(() => 0.5);
		const [x, z] = [h.x, h.z];
		wound(h, 2, { x: 1, z: 0 });
		expect([h.gait, h.health]).toEqual(['Gallop', HEALTH - 2]);
		const to = { ...h.to! };
		expect(Math.hypot(to.x - x, to.z - z)).toBeGreaterThan(20);
		for (let i = 0; i < 60; i++) graze(h, 0.1, home, { x: h.x, z: h.z - 40, speed: 0 }, () => 0.5);
		expect(Math.hypot(h.x - to.x, h.z - to.z)).toBeLessThan(1);
		wound(h, HEALTH, { x: 1, z: 0 });
		const at = [h.x, h.z];
		for (let i = 0; i < 20; i++) graze(h, 0.1, home, { x: h.x, z: h.z, speed: 9 }, () => 0.5);
		expect([h.x, h.z, h.health, h.down! > 1.9]).toEqual([...at, 0, true]);
	});
});

describe('the rail', () => {
	it('ties a horse left near its place there, and leaves one far off where it is', () => {
		const h = saddled(seeded(3), 1);
		expect(tied(h)).toBe(true);
		h.post = leave(h, { x: h.stall!.x + HITCH - 0.5, z: h.stall!.z });
		expect(tied(h)).toBe(true);
		h.post = leave(h, { x: h.stall!.x + HITCH + 2, z: h.stall!.z });
		expect(tied(h)).toBe(false);
		expect(h.post).toEqual({ x: h.stall!.x + HITCH + 2, z: h.stall!.z });
	});

	it('heals a tied horse within a minute and cheers it in a minute and a half, and one left loose pines and mends slowly', () => {
		const [at, loose] = [saddled(seeded(4), 0), saddled(seeded(5), 2)];
		loose.post = { x: loose.stall!.x + 20, z: loose.stall!.z };
		for (const h of [at, loose]) [h.health, h.content] = [1, 0.5];
		for (let i = 0; i < 30 * 60; i++) for (const h of [at, loose]) fare(h, 1 / 60, null);
		expect(at.content).toBeCloseTo(0.5 + 30 / 90, 2);
		for (let i = 0; i < 30 * 60; i++) for (const h of [at, loose]) fare(h, 1 / 60, null);
		expect(at.health).toBe(HEALTH);
		expect(at.content).toBe(1);
		expect(loose.health).toBeLessThan(3);
		expect(loose.content).toBeLessThan(0.5);
	});

	it('tires of a long gallop until it will not gallop, and a wound frightens it', () => {
		const h = saddled(seeded(6), 0);
		h.content = 0.6;
		for (let i = 0; i < 120 * 60; i++) fare(h, 1 / 60, 'Gallop');
		expect(h.content).toBeLessThan(SULKS);
		const before = (h.content = 0.8);
		wound(h, HEALTH / 3, { x: 1, z: 0 });
		expect(h.content).toBeLessThan(before);
	});

	it('leaves a wild horse to itself', () => {
		const h = foal(0, seeded(7));
		h.health = 1;
		fare(h, 100, null);
		expect([h.health, h.content]).toEqual([1, undefined]);
	});
});

describe('a way round', () => {
	const [house] = HAMLET;
	const across = (k: number) => ({ x: house.block.x - Math.sin(house.block.yaw) * k, z: house.block.z - Math.cos(house.block.yaw) * k });
	const [here, there] = [across(-house.block.d / 2 - 6), across(house.block.d / 2 + 6)];

	it('goes round a house rather than through it, a step at a time on open ground', () => {
		expect(clear(here, there)).toBe(false);
		const way = path(here, there)!;
		expect(way.at(-1)).toEqual(there);
		// From the middle of one square of 2 m to that of the next, but for both ends, which are anywhere in theirs.
		const legs = [here, ...way].slice(1).map((b, i) => Math.hypot(b.x - [here, ...way][i].x, b.z - [here, ...way][i].z));
		legs.forEach((leg, i) => expect(leg).toBeLessThan((i && i < legs.length - 1 ? 2 : 3) * Math.SQRT2 + 1e-6));
		for (const p of way.slice(1, -1)) expect(clear(p, p)).toBe(true);
		expect(ahead(here, way)).not.toBe(there);
	});

	it('is put out of a house it has got into', () => {
		const { block: b } = HAMLET[0];
		const at = { x: b.x + 0.5, z: b.z - 0.3 };
		unhoused(at, GIRTH);
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const [u, v] = [(at.x - b.x) * c - (at.z - b.z) * n, (at.x - b.x) * n + (at.z - b.z) * c];
		expect(Math.abs(u) >= b.w / 2 + GIRTH - 1e-6 || Math.abs(v) >= b.d / 2 + GIRTH - 1e-6).toBe(true);
	});

	it('goes round a lamp too, which the player cannot walk through either', () => {
		const [lamp] = LAMPS;
		const [from, to] = [{ x: lamp.x - 5, z: lamp.z }, { x: lamp.x + 5, z: lamp.z }];
		expect(clear(from, to)).toBe(false);
		const way = path(from, to)!;
		for (const p of way.slice(0, -1)) expect(Math.hypot(p.x - lamp.x, p.z - lamp.z)).toBeGreaterThan(1);
	});

	it('finds none when the ends are too far apart to look between', () => {
		expect(path({ x: -100, z: -100 }, { x: 100, z: 100 })).toBeNull();
	});
});

describe('far out', () => {
	it('keeps the wild herd in the valley, and leaves a horse of the party\'s where it was left', () => {
		const [wild, ours] = [foal(0, seeded(8)), saddled(seeded(9), 0)];
		for (const h of [wild, ours]) [h.x, h.z, h.post] = [400, -300, { x: 400, z: -300 }];
		graze(wild, 1 / 60, home, far, seeded(10));
		graze(ours, 1 / 60, home, far, seeded(11));
		expect(Math.max(Math.abs(wild.x), Math.abs(wild.z))).toBeLessThan(130);
		expect([ours.x, ours.z]).toEqual([400, -300]);
	});
});

describe('a save', () => {
	it('brings a horse back where it was left, as hurt and as happy as it was, and one that died still lying there', () => {
		const h = saddled(seeded(12), 2);
		Object.assign(h, { x: 300, z: -40, yaw: 1.2, post: { x: 301, z: -41 }, health: 4.5, content: 0.35 });
		const back = again(seeded(13), JSON.parse(JSON.stringify(kept(h))));
		expect([back.x, back.z, back.yaw, back.post, back.health, back.content, back.own, back.stall]).toEqual([300, -40, 1.2, { x: 301, z: -41 }, 4.5, 0.35, 2, h.stall]);
		expect(back.down).toBeUndefined();
		h.health = 0;
		expect(again(seeded(14), kept(h)).down).toBeGreaterThan(0);
	});

	it('brings a horse with no place of its own back to its stall', () => {
		const h = Object.assign(saddled(seeded(12), 2), { x: NaN, z: NaN, yaw: -300, post: { x: NaN, z: 1 } });
		const back = again(seeded(13), JSON.parse(JSON.stringify(kept(h))));
		expect([back.x, back.z, back.post]).toEqual([h.stall!.x, h.stall!.z, { x: h.stall!.x, z: h.stall!.z }]);
		expect(Math.abs(back.yaw)).toBeLessThanOrEqual(Math.PI);
	});
});

describe('coats', () => {
	it('colours the painted crest under the hair as the mane, the rest as the coat, and leaves white markings and dark hooves be', () => {
		const texels = Uint8ClampedArray.from([93, 69, 53, 255, 97, 63, 37, 255, 188, 188, 188, 255, 12, 10, 9, 255]);
		recolour(texels, 3);
		expect([...texels.slice(0, 3)]).toEqual(COATS[3].mane);
		expect(Math.max(...texels.slice(4, 7)) - Math.min(...texels.slice(4, 7))).toBeLessThan(10);
		expect([...texels.slice(8)]).toEqual([188, 188, 188, 255, 12, 10, 9, 255]);
	});

	it('dyes the hair darker at its roots than at its tips, and keeps what is cut away', () => {
		const texels = Uint8ClampedArray.from([0, 128, 255, 200, 255, 128, 255, 0]);
		dyed(texels, 0);
		expect(texels[0]).toBeLessThan(texels[4]);
		expect([texels[3], texels[7]]).toEqual([200, 0]);
	});
});

it('has a way round a house found in fewer steps where the ground was learnt ahead, and the same way', () => {
	const { block: b } = HAMLET[0];
	const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
	const off = (v: number) => ({ x: b.x + v * n, z: b.z + v * c });
	const looks = () => {
		const search = seekPath(off(b.d / 2 + 6), off(-b.d / 2 - 6));
		for (let steps = 1; ; steps++) {
			const { done, value } = search.next();
			if (done) return { steps, way: value };
		}
	};
	unknown();
	const fresh = looks();
	unknown();
	const learning = learns(b);
	for (let k = 0; k < 20_000; k++) expect(learning.next().done).toBe(false);
	const learnt = looks();
	expect(fresh.way!.length).toBeGreaterThan(5);
	expect(learnt.way).toEqual(fresh.way);
	expect(learnt.steps).toBeLessThan(fresh.steps / 2);
	unknown();
	for (let k = 0; k < 20_000; k++) learning.next();
	expect(looks().steps, 'and learns it anew when it is other').toBe(learnt.steps);
});
