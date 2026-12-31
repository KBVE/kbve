import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BOWL } from './bird';
import PLANS from './houses.json';
import type { Climber } from './ivy';
import { eggs, forest, hollow, housed, parted, woven, type Nest } from './nest';
import { HAMLET, footing, ground, road } from './valley';

const ivy = (house: string): Climber[] => JSON.parse(readFileSync(new URL(`./climbs/${house}.json`, import.meta.url), 'utf8'));
const built = HAMLET.flatMap(({ house }, i) => housed(i, ivy(house)) ?? []);

describe('nests', () => {
	it('are in the ivy of nearly every house that has any, where someone can look in', () => {
		expect(built.length).toBeGreaterThanOrEqual(HAMLET.filter(({ house }) => ivy(house).length).length - 2);
		for (const n of built) {
			const up = n.y + BOWL.high - ground({ x: n.x + n.out.x, z: n.z + n.out.z });
			expect(up, n.id).toBeGreaterThan(0.7);
			expect(up, n.id).toBeLessThan(2.1);
		}
	});

	it('hang on their ivy and have no leaf before them', () => {
		for (const house of new Set(HAMLET.map((h) => h.house))) {
			const plants = ivy(house);
			const foot = PLANS[house].ground;
			const nest = hollow(plants, foot);
			if (!nest) continue;
			const { at, out } = nest;
			const left = parted(plants, foot);
			const near = (p: Climber[]) => p.flatMap((c) => c.sprays).filter(([x, y, z]) => Math.hypot(x - at.x, y - at.y - 0.15, z - at.z) < 0.14).length;
			expect(near(left), house).toBe(0);
			// Some of it still grows about it.
			expect(left.flatMap((c) => c.sprays).filter(([x, y, z]) => Math.hypot(x - at.x, y - at.y, z - at.z) < 0.8).length, house).toBeGreaterThan(4);
			const stem = Math.min(...plants.flatMap((c) => c.stems.flatMap((s) => Array.from({ length: s.length / 4 }, (_, k) => new Vector3(s[k * 4], s[k * 4 + 1], s[k * 4 + 2]).distanceTo(at.clone().addScaledVector(out, -BOWL.wide - 0.02))))));
			expect(stem, house).toBeLessThan(0.01);
		}
	});

	it('are in trees near the road too, each by itself', () => {
		const all = forest();
		expect(all.length).toBeGreaterThan(3);
		all.forEach((n, i) => {
			expect(Math.abs(n.x - road(n.z))).toBeLessThan(28);
			for (const o of all.slice(0, i)) expect(Math.hypot(o.x - n.x, o.z - n.z)).toBeGreaterThan(14);
		});
		expect(forest()).toBe(all);
	});

	it('can be flown out of: the way out of one is open air', () => {
		for (const n of [...built, ...forest()]) {
			const [from, to] = [0.4, 1.2].map((far) => new Vector3(n.x + n.out.x * far, n.y + 0.2, n.z + n.out.z * far));
			expect(footing.struck(from, to), n.id).toBeNull();
		}
	});

	it('hold four to six eggs, all of them within the rim', () => {
		for (const own of [0, 0.4, 0.99]) {
			const count = eggs({ own } as Nest);
			expect(count).toBeGreaterThanOrEqual(4);
			expect(count).toBeLessThanOrEqual(6);
			const g = woven(count, 7);
			const [p, uv] = [g.getAttribute('position'), g.getAttribute('uv')];
			let some = 0;
			for (let i = 0; i < p.count; i++) {
				if (uv.getX(i) < 2 / 3) continue;
				some++;
				expect(Math.hypot(p.getX(i), p.getZ(i))).toBeLessThan(BOWL.wide * 0.7);
				expect(p.getY(i)).toBeLessThan(BOWL.high);
			}
			expect(some).toBe(count * 63);
			expect(g.index!.count / 3).toBeLessThan(1200);
		}
	});
});
