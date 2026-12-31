import { readFileSync } from 'node:fs';
import { afterEach, expect, it, vi } from 'vitest';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { GIRTH, clear, clearance, path } from './horse';
import { GATES, HAMLET, founded, replant, shut, woods, type Stand, type Tree } from './valley';

const own = woods();
const never = shut.gate;
afterEach(() => {
	replant(own);
	shut.gate = never;
});

it('a tree that has come since the last search is gone round, and one that is gone is not', () => {
	const at = Array.from({ length: 4000 }, (_, i) => ({ x: -100 + (i % 63) * 3, z: -100 + Math.floor(i / 63) * 3 })).find((p) => clearance(p) > 12)!;
	const [from, to] = [{ x: at.x - 9, z: at.z }, { x: at.x + 9, z: at.z }];
	const off = () => Math.min(...path(from, to)!.map((p) => Math.hypot(p.x - at.x, p.z - at.z)));
	expect([clear(from, to), off() < 2]).toEqual([true, true]);
	const tree: Tree = { ...own[0], ...at, size: 2 };
	replant([...own, tree]);
	expect(clear(from, to)).toBe(false);
	expect(off()).toBeGreaterThan(3);
	replant(own);
	expect([clear(from, to), off() < 2]).toEqual([true, true]);
});

it('whether a gate is shut is no matter to a way, so what is kept holds either way', () => {
	for (const g of GATES)
		for (let x = -4; x <= 4; x += 0.5)
			for (let z = -4; z <= 4; z += 0.5) {
				const free = [false, true].map((is) => ((shut.gate = () => is), clearance({ x: g.x + x, z: g.z + z }) >= GIRTH / 2));
				expect(free[0], `${x} ${z}`).toBe(free[1]);
			}
});

it('no place on a way is too near anything', () => {
	const b = HAMLET[0].block;
	let places = 0;
	for (let k = 0; k < 60; k++) {
		const from = { x: b.x + Math.cos(k) * (15 + (k % 20)), z: b.z + Math.sin(k) * (15 + (k % 20)) };
		if (clearance(from) < 1) continue;
		for (const p of path(from, { x: b.x - Math.cos(k * 1.3) * 25, z: b.z - Math.sin(k * 1.3) * 25 })?.slice(0, -1) ?? []) {
			places++;
			expect(clearance(p)).toBeGreaterThanOrEqual(GIRTH / 2 - 1e-6);
		}
	}
	expect(places).toBeGreaterThan(200);
});

it('there is no way into the middle of a house, nor out of one', () => {
	for (const { block: b } of HAMLET.slice(0, 5)) {
		const out = Array.from({ length: 16 }, (_, k) => ({ x: b.x + Math.cos(k * 0.3927) * 22, z: b.z + Math.sin(k * 0.3927) * 22 })).find((p) => clearance(p) > 1);
		if (!out) continue;
		expect(path(out, b), `${b.x} ${b.z}`).toBeNull();
	}
});

it('a way as long as the grid allows is looked for wherever it begins', () => {
	let found = 0;
	for (let x = -99; x < -20; x += 4)
		for (let z = -99; z < 50; z += 4) {
			// Just as wide and deep as `CELLS` holds, begun in the middle of a cell of the grid.
			const [from, to] = [{ x, z }, { x: x + 120, z: z + 48 }];
			if (found < 3 && clearance(from) > 2 && clearance(to) > 2) found += +!!path(from, to);
		}
	expect(found).toBe(3);
});

it('once the walls of the houses are known a way is what it would be had they always been', async () => {
	const lines = HAMLET.flatMap(({ block: b }) => Array.from({ length: 40 }, (_, k) => [{ x: b.x + Math.cos(k * 0.61) * (6 + (k % 9)), z: b.z + Math.sin(k * 0.61) * (6 + (k % 9)) }, { x: b.x - Math.cos(k * 0.83) * 12, z: b.z - Math.sin(k * 0.83) * 12 }]));
	const before = lines.map(([a, b]) => path(a, b));
	const plans = HAMLET.map(({ house }) => furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS] as Parameters<typeof goods>[0])));
	plans.forEach((plan, i) => founded(i, plan));
	const after = lines.map(([a, b]) => path(a, b));
	vi.resetModules();
	const [valley, horse] = [await import('./valley'), await import('./horse')];
	plans.forEach((plan, i) => valley.founded(i, plan));
	expect(after).toEqual(lines.map(([a, b]) => horse.path(a, b)));
	expect(after, 'the walls make no difference to these').not.toEqual(before);
});
