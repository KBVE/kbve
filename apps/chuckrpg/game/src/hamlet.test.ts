import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import PLANS from './houses.json';
import { LEFT, drawn } from './hamlet';
import { BURNS } from './lamps';
import { HEARTHS, surface } from './psx';
import { ALTAR, BARROWS, HAMLET, LAMPS, TOLL, boulders, fires, floor, footing, founded, height, logs, planted, road, type Stand } from './valley';
import { GREENS } from './villages';
import { DoubleSide, Vector3 } from 'three';
import { GIRTH } from './foe';
import { EYE, RADIUS } from './walker';
import { furnished, ROOM, goods, laid } from './household';

HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
/** Where a place on a house's plan is in the valley, and which way a way on it goes. */
const placed = ({ x, z, yaw }: { x: number; z: number; yaw: number }, u: number, v: number, at = true) => {
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	return { x: (at ? x : 0) + u * c + v * n, z: (at ? z : 0) - u * n + v * c };
};

type Box = { x: number; z: number; yaw: number; w: number; d: number };
const corners = ({ x, z, yaw, w, d }: Box) => {
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	return [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([u, v]) => ({ x: x + (u * w * c) / 2 + (v * d * n) / 2, z: z - (u * w * n) / 2 + (v * d * c) / 2 }));
};
/** Whether two turned boxes overlap, by the axes of both. */
const overlap = (a: Box, b: Box, gap = 0) =>
	[a, b].every((o) =>
		[o.yaw, o.yaw + Math.PI / 2].every((t) => {
			const axis = { x: Math.cos(t), z: -Math.sin(t) };
			const span = (box: Box) => corners(box).map((p) => p.x * axis.x + p.z * axis.z);
			const [p, q] = [span(a), span(b)];
			return Math.min(...p) - gap < Math.max(...q) && Math.min(...q) - gap < Math.max(...p);
		}),
	);

describe('the village', () => {
	it('has every house apart from the others', () => {
		HAMLET.forEach((a, i) => HAMLET.slice(i + 1).forEach((b) => expect(overlap(a.block, b.block, 1.5), `${a.house} and ${b.house}`).toBe(false)));
	});
	it('keeps off the road, the barrows, the lamps, the tollhouse and the altar', () => {
		for (const { house, block } of HAMLET) {
			for (const p of corners(block)) {
				expect(Math.abs(p.x - road(p.z)), house).toBeGreaterThan(3);
			}
			for (const b of BARROWS) expect(overlap(block, { x: b.x - 3, z: b.z, yaw: 0, w: 12, d: 14 }), house).toBe(false);
			for (const l of [...LAMPS, TOLL, ALTAR]) expect(overlap(block, { x: l.x, z: l.z, yaw: 0, w: 2, d: 2 }), house).toBe(false);
		}
	});
	it('has nothing lie or grow on a green, where its people meet', () => {
		for (const g of GREENS)
			for (const t of [...logs(g, g.r), ...boulders(g, g.r), ...planted(g)]) expect(Math.hypot(t.x - g.x, t.z - g.z), `${g.ref} ${t.x},${t.z}`).toBeGreaterThan(g.r);
	});
	it('levels the ground under each house, with its stone a step over it', () => {
		HAMLET.forEach((s, i) => {
			const under = [...corners(s.block), s.block].map((p) => height(p.x, p.z));
			expect(Math.max(...under) - Math.min(...under), s.house).toBeLessThan(0.02);
			const over = floor(i) + PLANS[s.house].ground - under[0];
			expect(over, s.house).toBeCloseTo(0.3, 2);
		});
	});

	it('leaves a house undrawn only where hardly any of the road has it in sight', () => {
		let [all, seen] = [0, 0];
		HAMLET.forEach((h, i) => {
			for (let z = -1300; z < 440; z += 2) {
				const from = { x: road(z), y: height(road(z), z) + EYE, z };
				const far = Math.hypot(h.x - from.x, h.z - z);
				if (Math.abs(far - LEFT) > 3) continue;
				all++;
				const steps = Math.ceil(far / 3);
				const clear = Array.from({ length: steps - 3 }, (_, k) => (k + 1) / steps).every((k) => height(from.x + (h.x - from.x) * k, z + (h.z - z) * k) < from.y + (floor(i) + 5 - from.y) * k);
				if (clear) seen++;
			}
		});
		expect(all).toBeGreaterThan(50);
		expect(seen / all).toBeLessThan(0.1);
	});
	it('draws a house again only once it is well within what it was left at', () => {
		expect([drawn(LEFT - 1, true), drawn(LEFT, true), drawn(LEFT - 1, false), drawn(LEFT - 21, false)]).toEqual([true, false, false, true]);
	});
	it('turns the widest door of each house to the road, or to the green', () => {
		for (const s of HAMLET) {
			const door = [...PLANS[s.house].doors].sort((a, b) => b[4] - a[4])[0];
			if (!door) continue;
			const way = placed(s, door[2], door[3], false);
			const at = placed(s, door[0], door[1]);
			if (HAMLET.indexOf(s) >= 15) {
				const green = [...GREENS].sort((a, b) => Math.hypot(a.x - at.x, a.z - at.z) - Math.hypot(b.x - at.x, b.z - at.z))[0];
				const [x, z] = [green.x - at.x, green.z - at.z];
				expect((way.x * x + way.z * z) / Math.hypot(x, z), s.house).toBeGreaterThan(0.8);
				continue;
			}
			const to = { x: road(at.z) - at.x, z: 0 };
			expect(Math.sign(way.x), s.house).toBe(Math.sign(to.x));
			expect(Math.abs(way.x), s.house).toBeGreaterThan(0.9);
		}
	});

	it('has a stair up to each door that is walked up a step at a time', () => {
		HAMLET.forEach((s, i) => {
			for (const [u, v, du, dv, , sill] of PLANS[s.house].doors) {
				const from = placed(s, u + du * 9, v + dv * 9);
				const to = placed(s, u + du * 0.3, v + dv * 0.3);
				const at = { ...from };
				let y = height(at.x, at.z);
				let most = 0;
				for (let k = 1; k <= 200; k++) {
					[at.x, at.z] = [from.x + ((to.x - from.x) * k) / 200, from.z + ((to.z - from.z) * k) / 200];
					const next = footing.ground(at, 0, y);
					most = Math.max(most, next - y);
					y = next;
				}
				expect(most, `${s.house} ${u},${v}`).toBeLessThanOrEqual(0.45);
				expect(Math.abs(y - floor(i) - sill), `${s.house} ${u},${v}`).toBeLessThan(0.2);
			}
		});
	});
	it('lets one walk in at each door, and through no wall', () => {
		HAMLET.forEach((s, i) => {
			for (const [u, v, du, dv, , sill] of PLANS[s.house].doors)
				for (const r of [RADIUS, GIRTH]) {
					const from = placed(s, u + du * 4, v + dv * 4);
					const to = placed(s, u - du * 2, v - dv * 2);
					const at = new Vector3(from.x, height(from.x, from.z), from.z);
					for (let k = 1; k <= 240; k++) {
						const far = Math.hypot(to.x - at.x, to.z - at.z);
						if (far < 0.05) break;
						at.x += ((to.x - at.x) / far) * 0.05;
						at.z += ((to.z - at.z) / far) * 0.05;
						footing.collide(at, r, at.y);
						at.y = footing.ground(at, r, at.y);
					}
					expect(Math.hypot(to.x - at.x, to.z - at.z), `${s.house} ${u},${v} ${r}`).toBeLessThan(0.3);
					expect(at.y, `${s.house} ${u},${v} ${r}`).toBeGreaterThan(floor(i) + sill - 0.3);
				}
		});
	});

	it('has what is within each furnished house stood where it is drawn, and in the way of one walking into it', () => {
		const tried = new Set<string>();
		HAMLET.forEach((s, i) => {
			const all = goods(PLANS[s.house]);
			if (!all.length || tried.has(s.house)) return;
			tried.add(s.house);
			const low = floor(i);
			let stopped = 0;
			for (const [kind, u, y, v] of laid(all)) {
				const girth = ROOM[kind];
				if (!girth) continue;
				const to = placed(s, u, v);
				expect(footing.ground(new Vector3(to.x, 0, to.z), 0, low + y + girth.h + 0.1) - low, `${s.house} ${kind} ${u},${v}`).toBeGreaterThan(y + girth.h - 0.1);
				if (girth.h < 0.5) continue;
				for (const [du, dv] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
					const from = placed(s, u + du * 1.4, v + dv * 1.4);
					const at = new Vector3(from.x, 0, from.z);
					at.y = footing.ground(at, RADIUS, low + 0.3);
					if (Math.abs(at.y - low - y) > 0.15) continue;
					for (let k = 0; k < 36; k++) {
						const far = Math.hypot(to.x - at.x, to.z - at.z);
						if (far < 0.05) break;
						at.x += ((to.x - at.x) / far) * 0.05;
						at.z += ((to.z - at.z) / far) * 0.05;
						footing.collide(at, RADIUS, at.y);
						at.y = footing.ground(at, RADIUS, at.y);
					}
					if (Math.hypot(to.x - at.x, to.z - at.z) > RADIUS * 0.8 && at.y - low - y < 0.1) stopped++;
					break;
				}
			}
			expect(stopped, s.house).toBeGreaterThan(0);
		});
	});
	it('has a way up from the door to each storey', () => {
		HAMLET.forEach((s, i) => {
			const { doors, levels, ground } = PLANS[s.house];
			if (levels.length < 2) return;
			const [u, v, du, dv, , sill] = [...doors].sort((a, b) => b[4] - a[4])[0];
			const start = placed(s, u - du * 1.2, v - dv * 1.2);
			const first = new Vector3(start.x, floor(i) + 2, start.z);
			first.y = footing.ground(first, RADIUS, floor(i) + sill);
			const seen = new Set<string>();
			const go = [first];
			let highest = first.y;
			const { w, d } = PLANS[s.house];
			const key = (p: Vector3) => `${Math.round(p.x / 0.25)},${Math.round(p.z / 0.25)},${Math.round(p.y / 1.5)}`;
			seen.add(key(first));
			while (go.length && seen.size < 40000 && highest - floor(i) <= levels[1] - 0.2) {
				const from = go.pop()!;
				for (const [dx, dz] of [[0.25, 0], [-0.25, 0], [0, 0.25], [0, -0.25]]) {
					const at = from.clone();
					for (let k = 0; k < 4; k++) {
						at.x += dx / 4;
						at.z += dz / 4;
						footing.collide(at, RADIUS, at.y);
						at.y = footing.ground(at, RADIUS, at.y);
					}
					if (Math.hypot(at.x - from.x - dx, at.z - from.z - dz) > 0.05 || Math.hypot(at.x - s.x, at.z - s.z) > Math.hypot(w, d) / 2 + 1 || at.y < floor(i) + ground - 0.5) continue;
					if (seen.has(key(at))) continue;
					seen.add(key(at));
					highest = Math.max(highest, at.y);
					go.push(at);
				}
			}
			expect(highest - floor(i), s.house).toBeGreaterThan(levels[1] - 0.2);
		});
	});

	it('has room to go through each door upright', () => {
		for (const s of HAMLET) for (const [u, v, , , wide, , head] of PLANS[s.house].doors) {
			expect(wide, `${s.house} ${u},${v}`).toBeGreaterThan(RADIUS * 2);
			expect(head, `${s.house} ${u},${v}`).toBeGreaterThan(EYE + 0.2);
		}
	});

	it('stops one walking through its walls from any side', () => {
		HAMLET.forEach((s, i) => {
			const { block } = s;
			const all = JSON.parse(readFileSync(new URL(`./stands/${s.house}.json`, import.meta.url), 'utf8')).walls as number[][];
			for (let k = 0; k < 16; k++) {
				const way = (k / 16) * Math.PI * 2;
				const at = new Vector3(block.x + Math.sin(way) * 40, 0, block.z + Math.cos(way) * 40);
				for (let n = 0; n < 900; n++) {
					const far = Math.hypot(block.x - at.x, block.z - at.z) || 1;
					at.x += ((block.x - at.x) / far) * 0.05;
					at.z += ((block.z - at.z) / far) * 0.05;
					footing.collide(at, RADIUS);
				}
				const [c, n] = [Math.cos(s.yaw), Math.sin(s.yaw)];
				const [lu, lv] = [(at.x - s.x) * c - (at.z - s.z) * n, (at.x - s.x) * n + (at.z - s.z) * c];
				expect(all.some(([x, z, w, d]) => Math.abs(lu - x) < w / 2 && Math.abs(lv - z) < d / 2), `${s.house} from ${k}, ${i}`).toBe(false);
			}
		});
	});


	it('has a roof over whoever looks up from under it', () => {
		expect(surface({ open: 1, baked: true }).side).toBe(DoubleSide);
	});

	it('has room for every fire about any house to light it at once', () => {
		for (const { x, z } of HAMLET) expect(fires().filter((f) => Math.hypot(f.x - x, f.z - z) < BURNS).length).toBeLessThanOrEqual(HEARTHS);
	});
});
