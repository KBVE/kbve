import { describe, expect, it } from 'vitest';
import { recipes } from './craft';
import { BEARS, DAMP, Flensing, PULL, STROKES, Scraping, Stitching, TUFTS, Tanning } from './hide';
import { action, actions } from './skill';

const DT = 1 / 60;
const of = (ref: 'skin-hide' | 'scrape-pelt' | 'tan-leather' | 'stitch-leather-boots') => action('leatherworking', ref);

describe('a leatherworker', () => {
	it('has something to make at the rack and at the bench', () => {
		expect(recipes('leatherworking', 'tanning-rack').map((a) => a.ref)).toEqual(['scrape-pelt', 'tan-leather']);
		expect(recipes('leatherworking', 'workbench').map((a) => a.ref)).toEqual(['plait-rope', 'scrape-pelt', 'stitch-leather-gloves', 'stitch-leather-shoes', 'stitch-leather-boots', 'plait-wolf-tooth-necklace', 'stitch-leather-pauldron', 'stitch-leather-vest', 'stitch-ranger-hood', 'stitch-pack', 'plait-knucklebone-necklace', 'stitch-riding-saddle']);
	});
});

/** Draws the knife along every stroke in so many seconds each. */
function flenses(level: number, each: number, off = 0) {
	const f = new Flensing(of('skin-hide'), level);
	for (let k = 0; k < STROKES && !f.spoiled; k++) {
		f.step(DT, 0, 0, false);
		for (let t = 0; t < each + 0.2 && f.stroke === k && !f.spoiled; t += DT) f.step(DT, Math.min(1, t / each), off, true);
	}
	return f;
}

describe('skinning', () => {
	it('is clean for a steady stroke, and goes through for a hasty one', () => {
		expect(flenses(0, 1.2).spotless).toBe(true);
		expect(flenses(0, 0.25).flaws).toBeGreaterThan(0);
		expect(flenses(6, 0.55).flaws).toBeLessThan(flenses(0, 0.35).flaws + 1);
	});

	it('slips when the knife leaves the line, and begins again only once it is let go and set down by the cut', () => {
		const f = new Flensing(of('skin-hide'), 0);
		f.step(DT, 0, 0, true);
		for (let t = 0; t < 0.5; t += DT) f.step(DT, t * 0.6, 0, true);
		const { cut } = f;
		expect(cut).toBeGreaterThan(0.2);
		expect(f.step(DT, cut, 0.2, true)).toBe('slips');
		expect([f.step(DT, cut, 0, true), f.flaws, f.cut]).toEqual(['idle', 1, cut]);
		f.step(DT, 0.9, 0, false);
		expect([f.step(DT, 0.9, 0, true), f.step(DT, 0.9, 0, true)]).toEqual(['idle', 'idle']);
		f.step(DT, cut, 0, true);
		expect(f.step(DT, cut + 0.005, 0, true)).toBe('cuts');
		expect(f.pull).toBeLessThan(PULL);
	});

	it('is spoiled by three flaws', () => {
		const f = new Flensing(of('skin-hide'), 0);
		for (let k = 0; k < BEARS; k++) {
			f.step(DT, 0, 0, false);
			f.step(DT, 0, 0, true);
			f.step(DT, 0, 1, true);
		}
		expect([f.spoiled, f.finished]).toEqual([true, false]);
	});
});

describe('scraping', () => {
	const down = (s: Scraping, u: number, presses: number, takes: number) => {
		for (let t = 0; t < presses; t += DT) s.step(DT, { u, h: 1 }, true);
		for (let t = 0; t < takes; t += DT) s.step(DT, { u, h: 1 - t / takes }, true);
		s.step(DT, { u, h: 0 }, true);
		for (let t = 0; t < 0.4; t += DT) s.step(DT, null, false);
	};
	it('takes the fur off in strokes down it that bear neither lightly nor long', () => {
		const s = new Scraping(of('scrape-pelt'), 0);
		for (let k = 0; k < TUFTS.across; k++) down(s, (k + 0.5) / TUFTS.across, 0.45, 0.5);
		expect([s.spotless, s.done]).toEqual([true, 1]);
	});
	it('takes nothing off lightly or upward, and tears for whoever never lets up', () => {
		const s = new Scraping(of('scrape-pelt'), 0);
		down(s, 0.1, 0, 0.3);
		expect(s.done).toBe(0);
		for (let t = 0; t < 0.6; t += DT) s.step(DT, { u: 0.1, h: t }, true);
		expect(s.done).toBe(0);
		for (let t = 0; t < 2; t += DT) s.step(DT, { u: 0.1, h: 0.5 }, true);
		expect(s.flaws).toBe(1);
	});
});

describe('tanning', () => {
	/** Daubs whichever part is driest once that is under `under`. */
	const tans = (level: number, under: number, every = 0.4) => {
		let n = 0;
		const t = new Tanning(of('tan-leather'), level, () => (n = (n * 7 + 3) % 11) / 11);
		let [time, since] = [0, 0];
		for (; time < 60 && !t.finished && !t.spoiled; time += DT) {
			since += DT;
			t.step(DT);
			const [k] = t.wet.map((w, k) => ({ w: t.tan[k] >= 1 ? 9 : w, k })).sort((a, b) => a.w - b.w);
			if (k.w < under && since > every) [since] = [0, t.daub(k.k)];
		}
		return { t, time };
	};
	it('is even leather for whoever daubs what pales', () => {
		const { t, time } = tans(0, 0.32);
		expect(t.spotless).toBe(true);
		expect(time).toBeLessThan(20);
	});
	it('cracks for whoever waits and is sodden for whoever pours it on', () => {
		expect(tans(0, -1).t.spoiled).toBe(true);
		expect(tans(0, 0.95, 0).t.spoiled).toBe(true);
		expect(DAMP.high).toBeLessThan(1);
	});
});

describe('stitching', () => {
	it('is even for holes as far apart as the first two, in boots, gloves and a pauldron alike', () => {
		for (const a of recipes('leatherworking', 'workbench').filter((a) => a.ref.startsWith('stitch-'))) {
			const s = new Stitching(a, a.required_level);
			let n = 0;
			while (!s.finished && n++ < 20) expect(s.pierce(s.last + s.gap * (1 + (n % 2 ? 0.2 : -0.2)), 0.01)).toBe('holds');
			expect(s.spotless).toBe(true);
			expect(n).toBeGreaterThan(4);
		}
	});
	it('counts a hole too near, too wide or beside the seam against it', () => {
		const s = new Stitching(of('stitch-leather-boots'), 2);
		expect([s.pierce(s.last + s.gap * 1.6, 0), s.pierce(s.last + s.gap * 0.1, 0), s.pierce(s.last + s.gap, 0.2)]).toEqual(['wide', 'near', 'off']);
		expect(s.spoiled).toBe(true);
	});
	it('is finished by no click at the end, sewn, unpicked or mended, in leather or cloth', () => {
		const all = [...actions('leatherworking'), ...actions('tailoring')].filter((a) => /^(stitch|sew|unpick|darn|weave|roll)-/.test(a.ref));
		for (const how of ['stitch-', 'sew-tears', 'unpick-leather', 'unpick-red', 'sew-red', 'darn-cloth']) expect(all.some((a) => a.ref.startsWith(how)), how).toBe(true);
		for (const a of all)
			for (const end of [1, 0.97, 1 - 1 / 40]) {
				const s = new Stitching(a, a.required_level + 20);
				const { done, last } = s;
				expect(s.pierce(end, 0), a.ref).toBe('wide');
				expect([s.finished, s.done, s.last, s.flaws], a.ref).toEqual([false, done, last, 1]);
				while (!s.finished) expect(s.pierce(s.last + s.gap, 0), a.ref).toBe('holds');
				expect([s.flaws, s.spotless], a.ref).toEqual([1, false]);
			}
	});
});
