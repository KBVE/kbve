import { describe, expect, it } from 'vitest';
import { BOTCHES, KINDS, Mending, PARTS, SIZES, SPARES, TRAY, mends, stood, wage } from './machinery';
import { cellOf, stationOf } from './lift';
import { Warren } from './warren';
import { dice } from './dungeon';

const worst = mends('winch');
const fits = (m: Mending) => m.spares.findIndex((s) => SIZES[s] === m.wheels[m.worn].size);

describe('what there is to mend', () => {
	it('is all made with what the clerk has, and paid for with more than it cost', () => {
		expect(PARTS).toEqual(['scrap-metal', 'spare-battery']);
		for (const w of KINDS) {
			expect(mends(w).inputs!.every((i) => (PARTS as string[]).includes(i.item_ref))).toBe(true);
			expect(wage(mends(w))).toBeGreaterThan(8);
		}
	});
});

describe('a mechanism', () => {
	it('lies on its board, clear of the spares', () => {
		for (let k = 0; k < 60; k++) {
			const m = new Mending(worst, 0, ((d) => () => d(1000) / 1000)(dice(k)));
			for (const { u, v, size } of m.wheels) expect(Math.abs(u) + size < 1 && v - size > -1 && v + size < TRAY - SIZES[2]).toBe(true);
			expect([...m.spares].sort()).toEqual([0, 1, 2]);
		}
	});
	it('turns evenly up to the worn part and slips from there on', () => {
		const m = new Mending(worst, 8, ((d) => () => d(1000) / 1000)(dice(4)));
		const steps = m.wheels.map(() => [] as number[]);
		let was = m.wheels.map((_, k) => m.turned(k));
		for (let i = 0; i < 120; i++) {
			m.step(1 / 60);
			const is = m.wheels.map((_, k) => m.turned(k));
			is.forEach((a, k) => steps[k].push(Math.abs(a - was[k]) * m.wheels[k].size));
			was = is;
		}
		steps.forEach((s, k) => expect(Math.max(...s) - Math.min(...s) > 1e-3, String(k)).toBe(k >= m.worn));
	});
	it('is mended by the right part out and one of its size in, as often as something is worn', () => {
		const m = new Mending(worst, 8);
		let n = 0;
		while (!m.finished && n++ < 9) {
			const w = m.wheels[m.worn];
			expect(m.touch(w.u, w.v)).toBe('takes');
			expect(m.touch(SPARES[fits(m)], TRAY)).toBe('fits');
		}
		expect([n, m.spotless, m.done]).toEqual([2, true, 1]);
	});
	it('is botched by the third mistake', () => {
		const m = new Mending(mends('bench'), 0);
		expect(m.touch(m.wheels[0].u, m.wheels[0].v)).toBe('sound');
		m.touch(m.wheels[m.worn].u, m.wheels[m.worn].v);
		for (let k = 1; k < BOTCHES; k++) expect(m.touch(SPARES[(fits(m) + 1) % 3], TRAY)).toBe('misfits');
		expect(m.botched).toBe(true);
	});
});

describe('a station', () => {
	it('has a bench and a winch to mend somewhere on every lift, each on a wall of its own', () => {
		let found = 0;
		for (let seed = 1; seed < 12; seed++) {
			const w = new Warren(seed);
			if (!w.shaft) continue;
			for (let level = 0; level < 3; level++) {
				const s = stationOf(w.shaft, level);
				const all = stood(s, w.open, w.props({ x: (s.x + 1.5) * 2.4, z: (s.z + 1.5) * 2.4 }, 6));
				expect(new Set(all.map(({ at }) => `${at.x},${at.z}`)).size).toBe(all.length);
				expect(all.length).toBeGreaterThan(1);
				found += all.length;
			}
			expect(cellOf(w.shaft, 0)).toBeDefined();
		}
		expect(found).toBeGreaterThan(20);
	});
});
