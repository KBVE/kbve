import { describe, expect, it } from 'vitest';
import { action } from './skill';
import { NICKS, Rocking, SCRAPES, Scraping, TUFTS, known, loose, workOf } from './stone';
import { flooded, shore } from './valley';

const plain = action('mining', 'gather-stone');

describe('the loose stones', () => {
	it('lie about the valley, both kinds, dry, apart and each with a name of its own', () => {
		const all = loose();
		expect(all.filter((s) => !s.mossy).length).toBeGreaterThan(14);
		expect(all.filter((s) => s.mossy).length).toBeGreaterThan(6);
		expect(new Set(all.map(known)).size).toBe(all.length);
		for (const s of all) expect(flooded(s.x, s.z) === 0 && shore(s.x, s.z) > 0).toBe(true);
		expect(all.every((s) => workOf(s).required_level === 0)).toBe(true);
	});
});

describe('rocking one loose', () => {
	it('comes of pushes in time with it', () => {
		const r = new Rocking(plain, 0);
		let t = 0;
		while (!r.finished && t < 20) {
			if (r.far < 0.05 || Math.abs((r.turn % 1) - 0.84) < 0.02) r.push();
			r.step(1 / 60);
			t += 1 / 60;
		}
		expect(r.spotless).toBe(true);
		expect(t).toBeLessThan(6);
	});
	it('does not come of pushing without looking', () => {
		const r = new Rocking(plain, 0);
		for (let k = 0; k < 600; k++) {
			if (k % 9 === 0) r.push();
			r.step(1 / 60);
		}
		expect(r.spotless).toBe(false);
		expect(r.flaws).toBeGreaterThan(3);
	});
	it('has more time for each push over its level', () => expect(new Rocking(plain, 20).wide).toBeGreaterThan(new Rocking(plain, 0).wide));
});

describe('scraping moss', () => {
	it('gives stone, and takes every tuft as it comes round', () => {
		expect(SCRAPES.outputs![0].item_ref).toBe('stone');
		const s = new Scraping(0);
		for (let k = 0; k < 2000 && !s.finished; k++) {
			const on = s.tufts.map((_, i) => (s.off[i] ? null : s.at(i))).find((at) => at && Math.abs(at[0]) < 0.3);
			if (on) expect(s.scrape(...on)).not.toBe(null);
			s.step(1 / 60);
		}
		expect([s.spotless, s.done, s.off.length]).toEqual([true, 1, TUFTS]);
	});
	it('is spoilt by nicks', () => {
		const s = new Scraping(0);
		for (let k = 0; k < NICKS; k++) expect(s.scrape(0, -0.98)).toBe(null);
		expect(s.spoilt).toBe(true);
	});
});
