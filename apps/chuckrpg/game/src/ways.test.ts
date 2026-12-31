import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { Spot } from './dungeon';
import { GIRTH } from './foe';
import { Warren } from './warren';
import { Ways, type Solid } from './ways';

const DT = 1 / 60;
const field = { open: () => true, props: () => [], swung: () => 0 };

/** Walks from one place to another, and says how near it came and how near the solids it went. */
function walk(ways: Ways, from: Spot, to: Spot, solids: Solid[] = [], level?: Warren) {
	const at = new Vector3(from.x, 0, from.z);
	let close = Infinity;
	for (let i = 0; i < 60 * 25; i++) {
		const way = ways.way(at, DT, at, to);
		if (!way) break;
		at.addScaledVector(way, 1.9 * DT);
		level?.footing.collide(at, GIRTH, 0);
		for (const { a, b, r } of solids) {
			const [x, z] = [b.x - a.x, b.z - a.z];
			const k = Math.min(1, Math.max(0, ((at.x - a.x) * x + (at.z - a.z) * z) / (x * x + z * z || 1)));
			close = Math.min(close, Math.hypot(at.x - a.x - x * k, at.z - a.z - z * k) - r);
		}
		if (Math.hypot(at.x - to.x, at.z - to.z) < 0.1) break;
	}
	return { at, gap: Math.hypot(at.x - to.x, at.z - to.z), close };
}

describe('the ways', () => {
	it.each([Infinity, -Infinity, NaN, 1e9])('lead nowhere to a place that is at %d', (far) => {
		const ways = new Ways(field);
		ways.update(DT, { x: 0, z: 0 }, []);
		const here = { x: 0.2, z: 0.2 };
		for (const there of [{ x: far, z: 1 }, { x: 1, z: far }, { x: far, z: NaN }]) {
			for (const [a, b] of [[here, there], [there, here]]) {
				expect(ways.clear(a, b)).toBe(false);
				expect(ways.free(a, b)).toBe(false);
				expect(ways.find(a, b)).toBe(null);
			}
			expect(ways.way({}, DT, here, there)).toBe(null);
			expect(ways.ahead(there, 0, 7)).toBe(null);
		}
	});

	it('go round a great body that lies across them, and into the crook of one', () => {
		const solids = [{ a: { x: -2.5, z: 0 }, b: { x: 2.5, z: 0.3 }, r: 0.5 }, { a: { x: 2.5, z: 0 }, b: { x: 2.5, z: 2 }, r: 0.3 }, { a: { x: -2.5, z: 0 }, b: { x: -2.5, z: 2 }, r: 0.3 }];
		const ways = new Ways(field);
		ways.update(DT, { x: 0, z: 0 }, solids);
		for (const [from, to] of [[{ x: 0.2, z: -4 }, { x: 0, z: 4 }], [{ x: 0, z: 1.2 }, { x: 0, z: -2 }], [{ x: -4, z: 0 }, { x: 0.4, z: 1.4 }]]) {
			const { gap, close } = walk(ways, from, to, solids);
			expect(gap).toBeLessThan(0.11);
			expect(close).toBeGreaterThan(0.05);
		}
	});

	it('go round what only some are barred by for those, and through it for the rest', () => {
		const bars = [{ a: { x: -2, z: 0 }, b: { x: 2, z: 0 }, r: 0.05 }];
		const [from, to] = [{ x: 0, z: -3 }, { x: 0, z: 3 }];
		const ways = new Ways(field);
		ways.update(1, { x: 0, z: 0 }, [], [], () => bars);
		expect(ways.way({}, DT, from, to)!.z).toBeCloseTo(1, 6);
		expect(ways.barred(() => ways.free(from, to))).toBe(false);
		expect(ways.free(from, to)).toBe(true);
		const { gap, close } = ways.barred(() => walk(ways, from, to, bars));
		expect([gap < 0.11, close > 0.05]).toEqual([true, true]);
		ways.update(1, { x: 0, z: 0 });
		expect(ways.barred(() => ways.free(from, to))).toBe(true);
	});

	it('are straight where nothing is in them, and go round someone who stands there', () => {
		const ways = new Ways(field);
		ways.update(1, { x: 0, z: 0 });
		expect(ways.way({}, DT, { x: 0, z: -4 }, { x: 0, z: 4 })!.z).toBeCloseTo(1, 6);
		ways.update(1, { x: 0, z: 0 }, [], [{ x: 0, z: 0 }]);
		// Nobody is in their own way.
		const own = { x: -3, z: -2.1 };
		ways.update(1, { x: 0, z: 0 }, [], [own]);
		const to = { x: 3.3, z: 2.9 };
		expect(ways.way({}, DT, own, to)!.x).toBeCloseTo(6.3 / Math.hypot(6.3, 5), 6);
		ways.update(1, { x: 0, z: 0 }, [], [{ x: 0, z: 0 }]);
		const at = { x: 0, z: 0 };
		expect(walk(ways, { x: 0, z: -4 }, { x: 0, z: 4 }, [{ a: at, b: at, r: 0 }]).close).toBeGreaterThan(GIRTH * 1.5);
	});

	it('go through a shut door only for those who open doors, and say when they are at it', () => {
		let tried = 0;
		for (let seed = 0; seed < 8; seed++) {
			const w = new Warren(seed);
			const door = w.block(0, 0).props.find((p) => p.kind === 'door');
			if (!door) continue;
			const [from, to] = [-1, 1].map((k) => ({ x: door.x + (door.turned ? k * 1.2 : 0), z: door.z + (door.turned ? 0 : k * 1.2) }));
			const ways = new Ways(w);
			ways.update(1, door);
			const round = ways.find(from, to);
			if (round && round.length < 12) continue;
			expect(ways.find(from, to, true)!.length).toBeLessThan(12);
			const who = {};
			const way = ways.way(who, DT, from, to, true)!;
			expect(Math.abs(door.turned ? way.x : way.z)).toBeGreaterThan(0.8);
			expect(ways.door(who, { x: from.x * 2 - door.x, z: from.z * 2 - door.z })).toBeNull();
			const near = { x: door.x + (from.x - door.x) * 0.5, z: door.z + (from.z - door.z) * 0.5 };
			expect(ways.door(who, near)).toBe(door);
			w.push(door, near);
			ways.update(1, door);
			expect(ways.find(from, to)!.length).toBeLessThan(12);
			expect(ways.door(who, near)).toBeNull();
			tried++;
		}
		expect(tried).toBeGreaterThan(3);
	});

	it('lead all the way to a place beside someone, wherever that is on the grid', () => {
		for (let k = 0; k < 24; k++) {
			const [x, z] = [0.13 * k, 0.07 * k];
			const ways = new Ways(field);
			ways.update(DT, { x, z }, [], [{ x, z }]);
			const to = { x: x + 0.78 * Math.sin(k), z: z + 0.78 * Math.cos(k) };
			expect(walk(ways, { x: x + 4 * Math.sin(k * 2), z: z + 4 * Math.cos(k * 2) }, to).gap, String(k)).toBeLessThan(0.11);
		}
	});

	it('lead as near as can be to what is inside something, and nowhere out of reach', () => {
		const solids = [{ a: { x: 0, z: 0 }, b: { x: 0, z: 0 }, r: 0.8 }];
		const ways = new Ways(field);
		ways.update(DT, { x: 0, z: 0 }, solids);
		const { gap } = walk(ways, { x: 0, z: -4 }, { x: 0, z: 0 }, solids);
		expect(gap).toBeGreaterThan(0.8);
		expect(gap).toBeLessThan(1.5);
		expect(ways.way({}, DT, { x: 0, z: 0 }, { x: 99, z: 0 })).toBeNull();
	});

	it('bring everyone with a way there, and nobody through a shut door', () => {
		let [came, kept] = [0, 0];
		for (let seed = 0; seed < 20; seed++) {
			const w = new Warren(seed);
			const ways = new Ways(w);
			ways.update(DT, w.start);
			for (const f of w.near(w.start, 12).flatMap(({ bx, bz }) => w.block(bx, bz).floor)) {
				if (Math.hypot(f.x - w.start.x, f.z - w.start.z) > 10) continue;
				const from = new Vector3(f.x, 0, f.z);
				w.footing.collide(from, GIRTH, 0);
				if (!ways.find(from, w.start)) {
					kept++;
					continue;
				}
				expect(walk(ways, from, w.start, [], w).gap, `seed ${seed} from ${f.x}, ${f.z}`).toBeLessThan(0.5);
				came++;
			}
		}
		expect(came).toBeGreaterThan(100);
		expect(kept).toBeGreaterThan(0);
	});

	it('go through a door once it is open', () => {
		let opened = 0;
		for (let seed = 0; seed < 40; seed++) {
			const w = new Warren(seed);
			for (const { bx, bz } of w.near(w.start, 10))
				for (const p of w.block(bx, bz).props) {
					if (p.kind !== 'door') continue;
					const on = (k: number) => (p.turned ? { x: p.x + k, z: p.z } : { x: p.x, z: p.z + k });
					const ways = new Ways(w);
					ways.update(1, on(1));
					const before = ways.way({}, DT, on(-1), on(1));
					w.push(p, on(1));
					ways.update(1, on(1));
					const way = ways.way({}, DT, on(-1), on(1))!;
					expect(p.turned ? way.x : way.z).toBeGreaterThan(0.5);
					if (!before) opened++;
				}
		}
		expect(opened).toBeGreaterThan(3);
	});
});
