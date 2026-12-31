import { describe, expect, it } from 'vitest';
import { GRID, PLUMBS, PUMP, Plumbing, turned } from './pipes';
import { HAMLET, ground, woods } from './valley';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
/** Turns pipe after pipe until there is a way through, looking as far ahead as it takes. */
function solves(p: Plumbing): number {
	const { w, h } = GRID;
	const goes = (x: number, y: number, enters: number, been: Set<number>): number[] | null => {
		if (x === w) return y === p.to ? [] : null;
		const k = y * w + x;
		if (x < 0 || y < 0 || y >= h || been.has(k)) return null;
		for (let by = 0; by < 4; by++) {
			const mask = turned(p.pipes[k], by);
			if (!(mask & enters)) continue;
			const out = mask & ~enters;
			const [dx, dy, back] = out === 1 ? [0, 1, 4] : out === 2 ? [1, 0, 8] : out === 4 ? [0, -1, 1] : [-1, 0, 2];
			const rest = goes(x + dx, y + dy, back, new Set([...been, k]));
			if (rest) return [k, by, ...rest];
		}
		return null;
	};
	const way = goes(0, p.from, 8, new Set())!;
	let turns = 0;
	for (let n = 0; n < way.length; n += 2) for (let by = 0; by < way[n + 1]; by++, turns++) p.turn(way[n]);
	return turns;
}

describe('the pump', () => {
	it('can always be mended, and runs once it is', () => {
		for (let seed = 1; seed < 60; seed++) {
			const p = new Plumbing(PLUMBS, 0, dice(seed * 31));
			expect(solves(p), String(seed)).toBeLessThan(45);
			expect(p.way().out).toBe(true);
			p.opens();
			for (let t = 0; t < 20 && !p.finished; t += DT) p.step(DT);
			expect(p.spotless).toBe(true);
		}
	});
	it('leaks for whoever leaves it, three times and no more', () => {
		const p = new Plumbing(PLUMBS, 0, dice(5));
		let leaks = 0;
		for (let t = 0; t < 200 && !p.spoiled; t += DT) leaks += Number(p.step(DT) === 'leaks');
		expect([leaks, p.spoiled]).toEqual([3, true]);
	});
	it('turns no pipe that is full, and any four times round', () => {
		const p = new Plumbing(PLUMBS, 0, dice(6));
		const was = [...p.pipes];
		for (let k = 0; k < 4; k++) p.turn(3);
		expect(p.pipes).toEqual(was);
		p.full.push(3);
		expect([p.turn(3), p.turn(99)]).toEqual([false, false]);
	});
	it('stands on level ground, clear of walls and trees', () => {
		const { x, z } = PUMP;
		for (const [a, b] of [[0.45, 0], [-0.45, 0], [0, 0.45], [0, -0.45]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
		expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.6 && Math.abs(z - w.z) < w.d / 2 + 0.6))).toBe(false);
		expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.5)).toBe(true);
	});
});
