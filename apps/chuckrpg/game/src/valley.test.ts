import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { KINDS } from './tree';
import { astray, BARROWS, CROWNS, crowns, HAMLET, HOUSE, LAMPS, TARN, TOLL, FRONT, flooded, footing, ground, height, land, planted, road, shape, span, standing, sunlit, tarn, woods } from './valley';
import { TOPS } from './ranges';
import { HEIGHTS, PEAKS } from './relief';
import { Walker } from './walker';
import { way } from './clock';

describe('the valley', () => {
	it('lets whoever walks over a barrow stand on its front and the lintel over its door, and go down before it', () => {
		for (const b of BARROWS) {
			const base = height(b.x + b.dx, b.z + b.dz);
			const at = (ahead: number, side = 0.3) => new Vector3(b.x + b.dx * ahead + b.dz * side, 0, b.z + b.dz * ahead - b.dx * side);
			expect(footing.ground(at(-1), 0, 9)).toBeCloseTo(base + FRONT.h + FRONT.cap.high, 3);
			expect(footing.ground(at(0.8), 0, 9)).toBeGreaterThan(base + 2.5);
			expect(footing.ground(at(0.8), 0, base)).toBeLessThan(base + 0.5);
			expect(footing.ground(at(2), 0, 9)).toBeLessThan(base + 0.5);
			const on = at(-2.2);
			footing.collide(on, 0.3, base + FRONT.h + FRONT.cap.high);
			expect(on.distanceTo(at(-2.2))).toBeLessThan(1e-9);
			const below = at(-0.2, 1.9);
			footing.collide(below, 0.3, base);
			expect((below.x - b.x) * b.dx + (below.z - b.z) * b.dz).toBeGreaterThan(0.29);
		}
	});

	it('is walked on where it is drawn', () => {
		for (const piece of [...land()].slice(0, 64)) {
			const p = shape(piece).getAttribute('position');
			for (let i = 0; i < p.count; i += 37) if (Math.abs(p.getX(i)) < 120 && Math.abs(p.getZ(i)) < 120) expect(ground({ x: p.getX(i), z: p.getZ(i) })).toBeCloseTo(p.getY(i), 3);
		}
	});

	it('keeps the tarn within its bank, shallow enough to wade, and off the road, the houses and the trees', () => {
		let [deepest, wet] = [0, 0];
		for (let x = TARN.x - 60; x <= TARN.x + 60; x++)
			for (let z = TARN.z - 60; z <= TARN.z + 60; z++) {
				const deep = flooded(x, z);
				if (!deep) continue;
				wet++;
				deepest = Math.max(deepest, deep);
				expect(Math.abs(x - road(z)), `${x},${z}`).toBeGreaterThan(6);
			}
		expect(deepest).toBeGreaterThan(0.8);
		expect(deepest).toBeLessThanOrEqual(TARN.deep + 0.01);
		expect(wet).toBeGreaterThan(1200);
		// Outward from its middle one comes up onto the bank once, and over the water.
		for (let a = 0; a < 6.28; a += 0.05) {
			let shores = 0;
			for (let r = 0; r < 50; r += 0.5) {
				const [now, next] = [r, r + 0.5].map((r) => height(TARN.x + Math.sin(a) * r, TARN.z + Math.cos(a) * r) < tarn());
				if (now && !next) shores++;
				if (shores && r < 24) expect(next, `${a} ${r}`).toBe(false);
			}
			expect(shores, `${a}`).toBeGreaterThan(0);
		}
		for (const t of planted({ x: TARN.x, z: TARN.z })) expect(flooded(t.x, t.z)).toBe(0);
		for (const { block: b } of HAMLET) expect(flooded(b.x, b.z)).toBe(0);
	});

	it('has no gap between fine ground and coarse', () => {
		const edges = new Map<string, number>();
		const pieces = [...land()].map((g) => shape(g).getAttribute('position'));
		for (const p of pieces.slice(64)) for (let i = 0; i < p.count; i++) edges.set(`${p.getX(i)},${p.getZ(i)}`, p.getY(i));
		for (const p of pieces.slice(0, 64))
			for (let i = 0; i < p.count; i++) {
				const [x, z] = [p.getX(i), p.getZ(i)];
				if (Math.abs(x) !== 128) continue;
				const [low, high] = [Math.floor(z / 4) * 4, Math.ceil(z / 4) * 4];
				const [a, b] = [edges.get(`${x},${low}`)!, edges.get(`${x},${high}`)!];
				expect(p.getY(i)).toBeCloseTo(low === high ? a : a + ((b - a) * (z - low)) / 4, 3);
			}
	});

	it('has a road that can be walked from end to end without a fall', () => {
		const feet = new Walker(road(110), 110, footing);
		feet.y = ground(feet);
		for (let i = 0; i < 60 * 120 && feet.z > -110; i++) {
			const [dx, dz] = [road(feet.z - 1) - feet.x, -1];
			const far = Math.hypot(dx, dz);
			feet.step(1 / 30, dx / far, dz / far);
			expect(feet.grounded).toBe(true);
		}
		expect(feet.z).toBeLessThanOrEqual(-110);
	});

	it('has mountains about it that are seen from its floor over the hills before them', () => {
		const [x, z] = [road(0), 0];
		const eye = height(x, z) + 1.7;
		for (const { id } of PEAKS) expect(height(TOPS[id][0], TOPS[id][1]), id).toBeGreaterThan(HEIGHTS.rock[1]);
		const skyline = Array.from({ length: 36 }, (_, i) => {
			let [best, high] = [-Infinity, 0];
			for (let far = 10; far < 1900; far += 6) {
				const y = height(x + Math.sin((i * Math.PI) / 18) * far, z + Math.cos((i * Math.PI) / 18) * far);
				if ((y - eye) / far > best) [best, high] = [(y - eye) / far, y];
			}
			return high;
		});
		expect(skyline.filter((y) => y > HEIGHTS.trees[1]).length).toBeGreaterThanOrEqual(14);
	});

	it('has a road over the pass into a second valley, nowhere steeper than a stair, and a floor there as wide as the first', () => {
		for (let z = -760; z < -110; z++) {
			const run = Math.hypot(1, road(z + 1) - road(z));
			expect(Math.abs(height(road(z + 1), z + 1) - height(road(z), z)) / run, `${z}`).toBeLessThan(0.62);
		}
		const top = Math.max(...Array.from({ length: 200 }, (_, i) => height(road(-200 - i), -200 - i)));
		expect(top).toBeGreaterThan(height(road(-120), -120) + 30);
		expect(top).toBeGreaterThan(height(road(-560), -560) + 12);
		const wide = (z: number) => Array.from({ length: 100 }, (_, i) => (i - 50) * 4).filter((off) => Math.abs(height(road(z) + off, z) - height(road(z), z)) < 9).length;
		expect(wide(-560)).toBeGreaterThanOrEqual(wide(0) * 0.8);
	});

	it('has no tree where snow lies', () => {
		for (const t of planted({ x: 448, z: 0 })) expect(t.y).toBeLessThan(HEIGHTS.snow[0]);
	});

	it('has no edge: whoever walks on goes on', () => {
		for (const at of [{ x: 6, z: 400 }, { x: 400, z: -300 }, { x: -20, z: -2000 }]) {
			const was = { ...at };
			footing.collide(at, 0.3, 0);
			expect(Math.hypot(at.x - was.x, at.z - was.z)).toBeLessThan(2);
		}
	});

	it('lays the ground and plants the trees about wherever its centre is', () => {
		const at = { x: 128, z: 960 };
		const first = land(at).next().value!;
		expect(Math.abs(first.position[0] - (at.x - 128))).toBeLessThan(1e-3);
		expect(Math.abs(first.position[2] - (at.z - 128))).toBeLessThan(1e-3);
		const trees = planted(at);
		expect(trees.length).toBeGreaterThan(500);
		for (const t of trees) expect(Math.max(Math.abs(t.x - at.x), Math.abs(t.z - at.z))).toBeLessThan(510);
		const near = planted({ x: 0, z: 0 }).filter((t) => Math.abs(t.x - 64) < 100 && Math.abs(t.z - 64) < 100);
		const again = planted({ x: 64, z: 64 }).filter((t) => Math.abs(t.x - 64) < 100 && Math.abs(t.z - 64) < 100);
		expect(again.map((t) => [t.x, t.z, t.kind])).toEqual(near.map((t) => [t.x, t.z, t.kind]));
	});

	it('stops a line where it meets the ground', () => {
		const [x, z] = [road(0), 0];
		const hit = footing.struck(new Vector3(x, height(x, z) + 5, z), new Vector3(x, height(x, z) - 5, z))!;
		expect(hit.at.y).toBeCloseTo(ground({ x, z }), 1);
		expect(footing.struck(new Vector3(x, 200, z), new Vector3(x + 5, 200, z))).toBeNull();
	});

	it('has both sun and shade', () => {
		const all = Array.from({ length: 400 }, (_, i) => [((i % 20) - 10) * 11, (Math.floor(i / 20) - 10) * 11]).map(([x, z]) => sunlit(x, height(x, z), z, way(0.35)));
		const lit = all.filter((s) => s > 0.5).length / all.length;
		expect(lit).toBeGreaterThan(0.3);
		expect(lit).toBeLessThan(0.95);
	});

	it('knows when the sun comes up over the hills and goes behind them', () => {
		for (let i = 0; i < 60; i++) {
			const [x, z] = [((i % 8) - 4) * 14, (Math.floor(i / 8) - 4) * 14];
			const [from, to] = span(x, height(x, z), z);
			expect(from).toBeLessThanOrEqual(Math.PI / 2);
			expect(to).toBeGreaterThanOrEqual(Math.PI / 2);
			if (from > -0.1) expect(sunlit(x, height(x, z), z, way(from - 0.12))).toBeLessThan(0.5);
			if (to - from > 0.5) expect(sunlit(x, height(x, z), z, way((from + to) / 2))).toBeGreaterThan(0.5);
		}
	});

	it('has trees that stand on the ground, off the road and clear of what was built', () => {
		const all = woods();
		const low = (t: (typeof all)[number]) => KINDS[t.kind].build === 'bush';
		for (const some of [all.filter(low), all.filter((t) => !low(t))]) expect(some.length).toBeGreaterThan(400);
		for (const t of all) {
			if (Math.max(Math.abs(t.x), Math.abs(t.z)) < 120) expect(t.y).toBeCloseTo(ground(t), 3);
			expect(Math.abs(t.x - road(t.z))).toBeGreaterThan(low(t) ? 4 : 5);
			for (const o of [TOLL, ...BARROWS]) expect(Math.hypot(t.x - o.x, t.z - o.z)).toBeGreaterThan(8);
		}
	});

	it('has trunks that neither a walker nor an arrow goes through, and an arrow goes over', () => {
		for (const t of woods().filter((t) => KINDS[t.kind].build !== 'bush' && Math.hypot(t.x, t.z) < 100).slice(0, 12)) {
			const at = { x: t.x + 0.05, z: t.z };
			footing.collide(at, 0.3, 0);
			expect(Math.hypot(at.x - t.x, at.z - t.z)).toBeGreaterThan(0.4);
			const shot = (up: number) => footing.struck(new Vector3(t.x, t.y + up, t.z - 2.5), new Vector3(t.x, t.y + up, t.z + 2.5));
			const hit = shot(2.2)!;
			expect(Math.hypot(hit.at.x - t.x, hit.at.z - t.z)).toBeLessThan(1);
			expect(hit.at.z).toBeLessThan(t.z);
			expect(shot(12)).toBeNull();
		}
	});

	it('has level ground before each barrow, and earth behind its front that does not show before it', () => {
		for (const { x, z, dx, dz } of BARROWS) {
			const at = (out: number, side: number) => ground({ x: x + dx * out + dz * side, z: z + dz * out - dx * side });
			for (const side of [-1.5, 0, 1.5]) {
				expect(Math.abs(at(1, side) - at(0, 0))).toBeLessThan(0.1);
				expect(at(-FRONT.d, side)).toBeGreaterThan(at(0, 0) + 2);
				expect(at(-FRONT.d, side)).toBeLessThan(at(0, 0) + FRONT.h + 0.35);
			}
			const feet = { x: x - dx * 0.2, z: z - dz * 0.2 };
			footing.collide(feet, 0.3, 0);
			expect((feet.x - x) * dx + (feet.z - z) * dz).toBeCloseTo(0.3);
		}
	});

	it('tells those who find their way about it what stands there: the front of a barrow, and the trunks of trees', () => {
		for (const { x, z, dx } of BARROWS) {
			const all = standing({ x, z });
			const front = all.filter((s) => s.r === 0 && Math.hypot((s.a.x + s.b.x) / 2 - (x - (dx * FRONT.d) / 2), (s.a.z + s.b.z) / 2 - z) < FRONT.w);
			expect(front.length).toBeGreaterThanOrEqual(4);
		}
		const t = woods().find((t) => KINDS[t.kind].build !== 'bush')!;
		expect(standing(t).some((s) => s.r > 0 && s.a.x === t.x && s.a.z === t.z)).toBe(true);
	});

	it('tells a shader where the road runs as it tells the rest', () => {
		const [much, size, from] = [...astray.matchAll(/vec2\(([-\d.]+),([-\d.]+)\)/g)].map((m) => [Number(m[1]), Number(m[2])]);
		const asides = [...astray.matchAll(/vec3\(([-\d.]+),([-\d.]+),([-\d.]+)\)/g)].map((m) => m.slice(1).map(Number));
		for (let z = -900; z <= 900; z += 7) {
			const [a, b, by] = asides[z < 0 ? 0 : 1];
			const t = Math.min(1, Math.max(0, (Math.abs(z) - a) / (b - a)));
			const at = [0, 1].reduce((sum, i) => sum + much[i] * Math.sin(z / size[i] + from[i]), by * t * t * (3 - 2 * t));
			expect(at).toBeCloseTo(road(z), 2);
		}
	});

	it('has a way under the tollhouse and between the lamps, and none through them', () => {
		const stands = (at: { x: number; z: number }) => {
			const to = { ...at };
			footing.collide(to, 0.3, 0);
			return Math.hypot(to.x - at.x, to.z - at.z) < 1e-6;
		};
		for (let z = -110; z <= 110; z += 0.5) expect(stands({ x: road(z), z })).toBe(true);
		const off = (HOUSE.from + HOUSE.to) / 2;
		expect(stands({ x: TOLL.x + Math.cos(TOLL.yaw) * off, z: TOLL.z - Math.sin(TOLL.yaw) * off })).toBe(false);
		expect(LAMPS.length % 2).toBe(0);
		for (const lamp of LAMPS) {
			expect(stands(lamp)).toBe(false);
		}
	});

	it('stops an arrow at the tollhouse, the room over the road and a lamp, and lets one through under the room', () => {
		const at = (across: number, up: number, along: number) => {
			const [c, s] = [Math.cos(TOLL.yaw), Math.sin(TOLL.yaw)];
			return new Vector3(TOLL.x + across * c + along * s, ground(TOLL) + up, TOLL.z - across * s + along * c);
		};
		const far = (across: number, up: number) => footing.struck(at(across, up, 8), at(across, up, -8))?.at.distanceTo(at(across, up, 8));
		expect(far(4, 1.5)).toBeCloseTo(8 - HOUSE.d / 2);
		expect(far(0, 4)).toBeCloseTo(8 - 1.5);
		expect(far(0, 1.5)).toBeUndefined();
		const hit = footing.struck(at(0, 1.5, 0), at(4, 1.5, 0))!;
		expect(hit.at.distanceTo(at(HOUSE.from, 1.5, 0))).toBeLessThan(1e-6);
		expect(hit.normal.dot(at(-1, 0, 0).sub(at(0, 0, 0)))).toBeCloseTo(1);
		const [lamp] = LAMPS;
		const y = ground(lamp) + 1;
		expect(footing.struck(new Vector3(lamp.x - 2, y, lamp.z), new Vector3(lamp.x + 2, y, lamp.z))!.at.x).toBeLessThan(lamp.x);
	});

	it('shades nothing at the rim of what is looked over for crowns, which goes on over all beyond it', () => {
		const { n, out } = CROWNS;
		const [tree] = woods().filter((t) => KINDS[t.kind].build !== 'bush');
		const all = crowns(KINDS.map(() => 9), [{ ...tree, x: -out, z: 0 }, { ...tree, x: 0, z: out }, { ...tree, x: 0, z: 0 }], { x: 0, z: 0 });
		expect(all[(n / 2) * n + n / 2]).toBeGreaterThan(200);
		for (let i = 0; i < n; i++) expect(all[i] + all[(n - 1) * n + i] + all[i * n] + all[i * n + n - 1]).toBe(0);
	});
});
