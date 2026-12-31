import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { BARROWS, OUTCROPS, STEEP, footing, ground, road } from './valley';
import { RUN, Walker } from './walker';

const steep = (x: number, z: number) => Math.hypot(ground({ x: x + 0.5, z }) - ground({ x: x - 0.5, z }), ground({ x, z: z + 0.5 }) - ground({ x, z: z - 0.5 }));
const up = (x: number, z: number) => Math.atan2(ground({ x: x + 0.5, z }) - ground({ x: x - 0.5, z }), ground({ x, z: z + 0.5 }) - ground({ x, z: z - 0.5 }));
const at = (x: number, z: number) => {
	const feet = new Walker(x, z, footing);
	feet.y = footing.ground(feet, 0.3, 0);
	return feet;
};
const clear = (x: number, z: number) => {
	const p = new Vector3(x, 0, z);
	footing.collide(p, 1, ground(p));
	return p.x === x && p.z === z;
};
/** Cliffs: places too steep to walk up for two metres about. */
const cliffs = (() => {
	const all: { x: number; z: number }[] = [];
	for (let x = -400; x <= 400; x += 8) for (let z = -400; z <= 400; z += 8) if ([0, 1, 2, -1].every((k) => steep(x + Math.sin(up(x, z)) * k, z + Math.cos(up(x, z)) * k) > STEEP[1] + 0.15) && clear(x, z)) all.push({ x, z });
	return all;
})();

describe('feet on a slope', () => {
	it('get no further up a cliff, running or jumping, and always down', () => {
		expect(cliffs.length).toBeGreaterThan(30);
		for (const { x, z } of cliffs) {
			const way = up(x, z);
			for (const jumps of [false, true]) {
				const feet = at(x, z);
				let gained = 0;
				for (let t = 0; t < 60; t++) {
					const was = { x: feet.x, z: feet.z };
					if (jumps && t % 45 === 0) feet.jump();
					feet.step(1 / 60, Math.sin(way), Math.cos(way));
					// Pushed along its foot, they may come to where it is not so steep.
					if (steep(was.x, was.z) > STEEP[1] + 0.1) gained += Math.max(0, ground(feet) - ground(was));
				}
				expect(gained).toBeLessThan(0.3);
			}
			const feet = at(x, z);
			for (let t = 0; t < 30; t++) feet.step(1 / 60, -Math.sin(up(feet.x, feet.z)), -Math.cos(up(feet.x, feet.z)));
			expect(ground(feet)).toBeLessThan(ground({ x, z }) - 0.5);
		}
	});

	it('run the road as fast as ever', () => {
		for (let z = -300; z < 300; z += 20) {
			const feet = at(road(z), z);
			const way = Math.atan2(road(z + 2) - road(z), 2);
			const from = { x: feet.x, z: feet.z };
			for (let t = 0; t < 30; t++) feet.step(1 / 60, Math.sin(way), Math.cos(way));
			expect(Math.hypot(feet.x - from.x, feet.z - from.z)).toBeGreaterThan(RUN * 0.5 * 0.85);
		}
	});

	it('get to all the ore and the barrows, and are never where they cannot get back to the road from', () => {
		const [cell, out] = [2, 700];
		const n = (out * 2) / cell;
		const place = (i: number) => i * cell - out;
		const high = Float32Array.from({ length: n * n }, (_, k) => ground({ x: place(k % n), z: place(Math.floor(k / n)) }));
		const slope = (k: number) => Math.hypot(high[k + 1] - high[k - 1], high[k + n] - high[k - n]) / (2 * cell);
		const inner = (k: number) => k % n > 0 && k % n < n - 1 && k >= n && k < n * (n - 1);
		const goes = (from: number, to: number) => slope(to) < STEEP[1] - 0.05 || high[to] <= high[from];
		const spread = (forth: boolean) => {
			const start = (out / cell) * n + Math.round((road(0) + out) / cell);
			const [seen, next] = [new Uint8Array(n * n), [start]];
			seen[start] = 1;
			for (let a = next.pop(); a !== undefined; a = next.pop())
				for (const d of [1, -1, n, -n, n + 1, n - 1, 1 - n, -1 - n]) {
					const b = a + d;
					if (!inner(b) || seen[b] || !(forth ? goes(a, b) : goes(b, a))) continue;
					seen[b] = 1;
					next.push(b);
				}
			return seen;
		};
		const [there, back] = [spread(true), spread(false)];
		const stuck = [...there.keys()].filter((k) => there[k] && !back[k] && Math.max(Math.abs(place(k % n)), Math.abs(place(Math.floor(k / n)))) < out - 10);
		expect(stuck.map((k) => [place(k % n), place(Math.floor(k / n))])).toEqual([]);
		const by = ({ x, z }: { x: number; z: number }, far: number) => [...there.keys()].some((k) => there[k] && Math.hypot(place(k % n) - x, place(Math.floor(k / n)) - z) < far);
		for (const o of OUTCROPS) expect(by(o, Math.max(o.w, o.d) / 2 + 2), `ore at ${o.x}, ${o.z}`).toBe(true);
		for (const b of BARROWS) expect(by({ x: b.x + b.dx * 2, z: b.z + b.dz * 2 }, 2), `barrow at ${b.x}, ${b.z}`).toBe(true);
	});
});
