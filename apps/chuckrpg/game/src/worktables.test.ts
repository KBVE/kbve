import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { entered } from './entered';
import { INN } from './folk';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { FACED, NEAR } from './systems/leather';
import { BOARDS, bench, rack, table } from './tannery';
import { HAMLET, footing, founded, ground, solids, stopped, type Stand } from './valley';
import { EYE, RADIUS, Walker } from './walker';

// Its end wall is next to the tailor's table.
const { house } = HAMLET[INN];
founded(INN, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house] as Parameters<typeof goods>[0])));

/** How near a side anyone's middle gets, in metres: a wall across from it may press them a little closer than they stand. */
const NEAREST = RADIUS - 0.05;
type At = { x: number; z: number };
const shape = (b: (typeof BOARDS)[number]) => (b.at === 'tanning-rack' ? rack() : b.skill === 'tailoring' ? table() : bench());
const solidOf = (b: (typeof BOARDS)[number]) => solids().find((s) => s.yaw === b.yaw && Math.hypot(s.x - b.x, s.z - b.z) < 1)!;
/** How far a place is out from a solid's sides, less than none within it. */
const off = (s: ReturnType<typeof solidOf>, { x, z }: At) => {
	const [c, n] = [Math.cos(s.yaw), Math.sin(s.yaw)];
	const [dx, dz] = [x - s.x, z - s.z];
	return Math.max(Math.abs(dx * c - dz * n) - s.w / 2, Math.abs(dx * n + dz * c) - s.d / 2);
};
const WAYS = Array.from({ length: 24 }, (_, i) => (i / 24) * Math.PI * 2);

describe('the leatherworker\'s things and the tailor\'s table', () => {
	it('are as solid as they are large', () => {
		for (const b of BOARDS) {
			const s = solidOf(b);
			const g = shape(b);
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
			for (const [u, v] of [[min.x, min.z], [min.x, max.z], [max.x, min.z], [max.x, max.z]]) expect(Math.abs(off(s, { x: b.x + u * c + v * n, z: b.z - u * n + v * c })), `${b.skill} ${b.at}`).toBeLessThan(0.06);
		}
	});

	it('stop whoever walks into them, from every side, and are worked at from there', () => {
		for (const b of BOARDS) {
			const s = solidOf(b);
			const middle = new Vector3(b.x, ground(b) + b.high, b.z);
			let begun = 0;
			for (const way of WAYS) {
				const feet = new Walker(s.x + Math.sin(way) * 1.6, s.z + Math.cos(way) * 1.6, footing);
				feet.y = footing.ground(feet, RADIUS, 0);
				const free = { x: feet.x, z: feet.z };
				footing.collide(free, RADIUS, feet.y);
				if (Math.hypot(free.x - feet.x, free.z - feet.z) > 0.01) continue;
				begun++;
				for (let t = 0; t < 90; t++) {
					const far = Math.hypot(s.x - feet.x, s.z - feet.z);
					feet.step(1 / 60, (s.x - feet.x) / far, (s.z - feet.z) / far);
					expect(off(s, feet), `${b.at} from ${way}`).toBeGreaterThan(NEAREST);
				}
				const eye = new Vector3(feet.x, feet.y + EYE, feet.z);
				const look = new Vector3(s.x, middle.y, s.z).sub(eye).normalize();
				const to = middle.clone().sub(eye);
				expect(to.length(), `${b.skill} ${b.at} from ${way}`).toBeLessThan(NEAR);
				expect(to.normalize().dot(look), `${b.skill} ${b.at} from ${way}`).toBeGreaterThan(FACED);
			}
			expect(begun, b.at).toBeGreaterThan(WAYS.length * 0.7);
		}
	});

	it('hold nobody who joins or loads where they stand', () => {
		for (const b of BOARDS) {
			const s = solidOf(b);
			for (const u of [-0.5, -0.2, 0, 0.2, 0.5])
				for (const v of [-0.3, 0, 0.3]) {
					let went = 0;
					for (const way of WAYS.filter((_, i) => i % 6 === 0)) {
						const from = entered({ x: s.x + u, z: s.z + v });
						const feet = new Walker(from.x, from.z, footing);
						feet.y = from.y;
						feet.step(1 / 60, 0, 0);
						expect(off(s, feet)).toBeGreaterThan(NEAREST);
						const was = { x: feet.x, z: feet.z };
						for (let t = 0; t < 120; t++) feet.step(1 / 60, Math.sin(way), Math.cos(way));
						expect(off(s, feet)).toBeGreaterThan(NEAREST);
						went = Math.max(went, Math.hypot(feet.x - was.x, feet.z - was.z));
					}
					expect(went, `${b.at} ${u} ${v}`).toBeGreaterThan(3);
				}
		}
	});

	it('are in the way of what is no higher than they are, and not of what goes over', () => {
		for (const b of BOARDS) {
			const s = solidOf(b);
			const past = (up: number) => stopped(new Vector3(s.x - 2, ground(b) + up, s.z), new Vector3(s.x + 2, ground(b) + up, s.z));
			expect([past(0.5) !== null, past(2.2)], b.at).toEqual([true, null]);
		}
	});
});
