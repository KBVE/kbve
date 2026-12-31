import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { barred, before, clocked, closed, inside, opens, parted, shutOut, swings } from './closing';
import { DOORS, type Leaf } from './doorways';
import { FOLK, INN, task } from './folk';
import PLANS from './houses.json';
import { furnished, goods } from './household';
import { HAMLET, footing, founded, indoors, type Stand } from './valley';
import { RADIUS, Walker } from './walker';

const NONE = new Set<Leaf>();
const quarters = Array.from({ length: 96 }, (_, k) => k / 4);
const off = (l: Leaf, far: number, y = l.y) => ({ x: l.way.x + l.nx * far, y, z: l.way.z + l.nz * far });
const out = (l: Leaf, at: { x: number; z: number }) => (at.x - l.x) * l.nx + (at.z - l.z) * l.nz;
/** Walks from one place toward another as a player does, and returns where they end. */
function walks(from: { x: number; y: number; z: number }, to: { x: number; z: number }, hours: number, ajar: ReadonlySet<Leaf> = NONE) {
	const at = { ...from };
	const far = Math.hypot(to.x - at.x, to.z - at.z);
	const [dx, dz] = [(to.x - at.x) / far, (to.z - at.z) / far];
	for (let gone = 0; gone < far; gone += 0.05) {
		const was = { ...at };
		at.x += dx * 0.05;
		at.z += dz * 0.05;
		barred(was, at, RADIUS, hours, ajar);
	}
	return at;
}

describe('the houses of the village', () => {
	it('are each open and shut at some hour, but the inn and those that are nobody’s, which are always open', () => {
		HAMLET.forEach((h, at) => {
			const shut = quarters.filter((q) => closed(at, q)).length;
			if (h.house === 'inn' || (!FOLK.some((v) => v.home === at || v.work === at) && ![0, 3, 4].includes(at))) expect(shut, `${at} ${h.house}`).toBe(0);
			else expect(shut > 0 && shut < 96, `${at} ${h.house}: ${shut}`).toBe(true);
		});
		expect(quarters.some((q) => closed(INN, q))).toBe(false);
	});
	it('are open while someone works in them, and shut while all who live there sleep', () => {
		for (const v of FOLK)
			for (const q of quarters) if (v.work !== undefined && task(v, q) === 'work') expect(closed(v.work, q), `${v.id} at ${q}`).toBe(false);
		expect([closed(6, 3), closed(6, 12), closed(6, 24 * 9 + 3)]).toEqual([true, false, true]);
	});
	it('say when they open', () => {
		HAMLET.forEach((_, at) => {
			for (const q of quarters.filter((q) => closed(at, q))) expect(closed(at, opens(at, q)), `${at} at ${q}`).toBe(false);
		});
		expect([opens(3, 2.1), opens(3, 21), opens(3, 24 * 4 + 23)]).toEqual([8, 8, 8]);
		expect([clocked(8), clocked(5.5), clocked(21.75)]).toEqual(['8:00', '5:30', '21:45']);
	});
});

describe('a door that is shut', () => {
	const night = 3;
	const shut = DOORS.filter((l) => closed(l.at, night));
	it('stops who comes to it, from straight ahead and aslant', () => {
		expect(shut.length).toBeGreaterThan(15);
		for (const l of shut)
			for (const aside of [-0.8, 0, 0.8]) {
				const from = off(l, 3);
				const to = off(l, -3);
				const end = walks({ ...from, x: from.x - l.nz * aside, z: from.z + l.nx * aside }, { x: to.x + l.nz * aside * 0.2, z: to.z - l.nx * aside * 0.2 }, night);
				expect(out(l, end), `${HAMLET[l.at].house} ${aside}`).toBeGreaterThan(RADIUS - 0.01);
			}
	});
	it('lets out whoever is within, from anywhere in its doorway', () => {
		for (const l of shut)
			for (const far of [-2, -0.3, -0.05, 0, 0.05, 0.2]) expect(out(l, walks(off(l, far - out(l, l.way)), off(l, 3), night)), `${HAMLET[l.at].house} ${far}`).toBeGreaterThan(2);
	});
	it('moves nobody who stands by it', () => {
		for (const l of shut)
			for (const far of [-0.2, 0.02, 0.15, 0.3, 1]) {
				const at = off(l, far);
				const was = { ...at };
				barred(was, at, RADIUS, night, NONE);
				expect(at).toEqual(was);
			}
	});
	it('swings at night only for who is right behind it, or free to come and go', () => {
		for (const l of shut)
			for (let far = -2.55; far < 2.6; far += 0.1)
				for (let aside = -2.47; aside < 2.5; aside += 0.1) {
					const at = { x: l.way.x + l.nx * far + l.nz * aside, z: l.way.z + l.nz * far - l.nx * aside };
					if (Math.abs(Math.abs(aside) - l.gap / 2) < 0.02) continue;
					const near = Math.hypot(far, aside) < 2.6;
					const behind = before(l, at).out <= 0 && Math.abs(aside) <= l.gap / 2;
					expect(swings(l, at, night, false), `${HAMLET[l.at].house} ${far},${aside}`).toBe(near && behind);
					expect([swings(l, at, night, true), swings(l, at, opens(l.at, night), false)]).toEqual([near, near]);
				}
	});
	describe('with the walls about it', () => {
		HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
		const through = (l: Leaf, at: { x: number; z: number }) => before(l, at).aside <= l.gap / 2 && Math.hypot(at.x - l.way.x, at.z - l.way.z) < 1.5;
		/** Walks by way of each place in turn with the doors as they swing, and tells whether they went in by this one and where they end. */
		const goes = (l: Leaf, from: { x: number; y?: number; z: number }, by: { x: number; z: number }[], hours: number) => {
			const feet = new Walker(from.x, from.z, footing);
			feet.y = from.y ?? footing.ground(feet, 0, 0);
			const own = DOORS.filter((d) => d.at === l.at).map((d) => ({ d, left: 0 }));
			const ajar = new Set<Leaf>();
			let [k, entered] = [0, false];
			for (let t = 0; t < 600 && k < by.length; t++) {
				for (const o of own) {
					o.left = swings(o.d, feet, hours, false) ? 1.2 : Math.max(0, o.left - 1 / 60);
					if (o.left) ajar.add(o.d);
					else ajar.delete(o.d);
				}
				const far = Math.hypot(by[k].x - feet.x, by[k].z - feet.z);
				if (far < 0.35) {
					k++;
					continue;
				}
				const was = { x: feet.x, y: feet.y, z: feet.z };
				feet.step(1 / 60, (by[k].x - feet.x) / far, (by[k].z - feet.z) / far);
				barred(was, feet, RADIUS, hours, ajar);
				entered ||= out(l, feet) < -0.1 && through(l, feet);
			}
			return { k, entered, at: { x: feet.x, z: feet.z } };
		};
		it('lets in nobody at night who comes from anywhere about the house, and by day all who get to it', () => {
			for (const l of shut) {
				const { x, z, yaw, w, d } = HAMLET[l.at].block;
				const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
				const starts = [];
				for (let e = 0; e < 4; e++)
					for (let s = -0.5; s <= 0.5; s += 0.04) {
						const [u, v] = [[s * w, d / 2 + 0.7], [s * w, -d / 2 - 0.7], [w / 2 + 0.7, s * d], [-w / 2 - 0.7, s * d]][e];
						starts.push({ x: x + u * c + v * n, z: z - u * n + v * c });
					}
				// Round the corner of the doorway, behind its plane.
				for (let far = -2.4; far < 0; far += 0.3) for (let aside = -2.4; aside <= 2.4; aside += 0.3) {
					const from = { x: l.way.x + l.nx * far + l.nz * aside, z: l.way.z + l.nz * far - l.nx * aside };
					if (!indoors(l.at, from.x, from.z) && !through(l, from)) starts.push(from);
				}
				let [came, near] = [0, 0];
				for (const from of starts) {
					if (Math.hypot(from.x - l.way.x, from.z - l.way.z) > 7) continue;
					const to = [off(l, 1.2), off(l, -1.2)];
					const at = goes(l, from, to, night);
					expect(at.entered, `${HAMLET[l.at].house} from ${from.x},${from.z}`).toBe(false);
					if (!at.k) continue;
					near++;
					if (goes(l, from, to, opens(l.at, night)).entered) came++;
				}
				expect(near, `${HAMLET[l.at].house} ${l.way.x}`).toBeGreaterThan(0);
				expect(came, `${HAMLET[l.at].house} ${l.way.x}`).toBe(near);
			}
		});
		it('has the eaves before it be without, and the rooms behind it within', () => {
			for (const l of shut) {
				const [porch, room] = [off(l, 0.8), off(l, -before(l, l.way).out - 0.8)];
				const eaves = [-1.5, 1.5].map((aside) => ({ x: l.way.x + l.nx * 0.8 + l.nz * aside, z: l.way.z + l.nz * 0.8 - l.nx * aside }));
				expect([porch, ...eaves, room].map((at) => inside(l.at, at)), `${HAMLET[l.at].house} ${l.way.x}`).toEqual([false, false, false, true]);
				expect([shutOut(porch, room, night), shutOut(room, porch, night), shutOut(porch, room, night, new Set([l])), shutOut(porch, room, opens(l.at, night))]).toEqual([true, false, false, false]);
				expect([parted(room, porch, night), parted(porch, room, night), parted(porch, eaves[0], night)]).toEqual([true, true, false]);
			}
		});
		it('lets out at night whoever is within', () => {
			for (const l of shut) {
				const from = off(l, -1.2);
				expect(out(l, goes(l, { ...from, y: l.y }, [off(l, 1.5)], night).at), `${HAMLET[l.at].house} ${l.way.x}`).toBeGreaterThan(1);
			}
		});
	});
	it('lets one in by day, while it stands open for another, and up on the floor above', () => {
		for (const l of shut) {
			const all = new Set(DOORS.filter((o) => o.at === l.at));
			expect(out(l, walks(off(l, 3), off(l, -3), night, all))).toBeLessThan(-1);
			expect(out(l, walks(off(l, 3, l.y + l.high + 0.5), off(l, -3), night))).toBeLessThan(-1);
			const hour = opens(l.at, night);
			expect(out(l, walks(off(l, 3), off(l, -3), hour))).toBeLessThan(-1);
		}
	});
});
