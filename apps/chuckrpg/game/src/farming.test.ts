import { describe, expect, it } from 'vitest';
import { DAY } from './clock';
import { BEDS, CROPS, DAMP, Furrow, GARDEN, HOLES, Pull, Sowing, bedAt, brings, draws, fallow, grow, grows, hole, kept, pace, pour, phase, state, straight, type Bed, type Crop } from './farming';
import { height, road, standing, trodden } from './valley';

const DT = 1 / 60;
const sown = (crop: Crop, more: Partial<Bed> = {}): Bed => ({ ...fallow(), furrows: [1, 1], crop, holes: [1, 1, 1, 1, 1, 1], ...more });

describe('the plot', () => {
	it('is level, clear of the road and the houses, and nothing stands on it', () => {
		for (let b = 0; b < BEDS; b++)
			for (let k = 0; k < HOLES; k++) {
				const { x, z } = hole(b, k);
				expect(bedAt(x, z)).toBe(b);
				expect(Math.abs(height(x, z) - height(GARDEN.x, GARDEN.z))).toBeLessThan(0.12);
				expect(Math.abs(x - road(z))).toBeGreaterThan(5);
				expect(trodden(x, z)).toBeGreaterThan(1.5);
				for (const s of standing({ x, z })) expect(Math.hypot(s.a.x - x, s.a.z - z)).toBeGreaterThan(s.r + 0.3);
			}
		expect(bedAt(GARDEN.x + 4, GARDEN.z)).toBeNull();
	});
});

describe('a bed', () => {
	it('grows as long as its row says when it is kept damp, and slower dry, drowned or both, and faster fed', () => {
		for (const crop of CROPS) {
			const b = sown(crop);
			for (let t = 0; t < grows(crop).grow_days * DAY - 5; t += 5) {
				b.wet.fill(0.5);
				grow(b, 5);
			}
			expect(state(b), crop).toBe('growing');
			b.wet.fill(0.5);
			grow(b, 6);
			expect(state(b), crop).toBe('ripe');
		}
		expect(pace(sown('greens'))).toBeLessThan(0.5);
		expect(pace(sown('greens', { wet: Array(HOLES).fill(0.95) }))).toBeLessThan(0.5);
		expect(pace(sown('greens', { wet: Array(HOLES).fill(0.5), fed: true }))).toBeGreaterThan(1);
	});

	it('goes through every stage of its row and is not ripe before it is', () => {
		for (const crop of CROPS) {
			const seen = new Set(Array.from({ length: 101 }, (_, i) => phase(sown(crop, { grown: i / 100 }))));
			expect(seen.size).toBe(grows(crop).stages.length);
			expect(phase(sown(crop, { grown: 0.999 }))).toBe(grows(crop).stages.length - 2);
		}
	});

	it('dries within the day', () => {
		const b = sown('carrot', { wet: Array(HOLES).fill(0.8) });
		grow(b, DAY);
		expect(Math.max(...b.wet)).toBe(0);
	});

	it('comes back out of a save as it was, and out of a spoiled one whole', () => {
		const b = sown('wheat', { grown: 0.4, wet: [0.1, 0.2, 0.3, 0.4, 0.5, 0.6], ends: [1, 0], fed: true });
		const back = kept(JSON.parse(JSON.stringify([fallow(), b])));
		expect(back).toHaveLength(BEDS);
		expect(back[1]).toEqual(b);
		for (const bad of [undefined, 3, 'x', [null, 4, { crop: 'gold', grown: 'x', holes: [9], wet: null }]]) for (const one of kept(bad)) expect([state(one), one.holes.length, one.wet.length]).toEqual(['fallow', HOLES, HOLES]);
	});
});

describe('tilling', () => {
	const along = (f: Furrow, speed: number, off: (u: number) => number) => {
		for (let u = 0; u <= 1 && f.done < 1; u += speed * DT) f.step(DT, u, off(u));
		return f;
	};
	it('is done by a straight, steady pull', () => {
		const f = along(new Furrow(0, straight(0)), 0.8, () => 0.02);
		expect([f.done, f.flaws]).toEqual([1, 0]);
	});
	it('is marked by a crooked one, but once for each swerve, and by a hasty one', () => {
		const f = along(new Furrow(0, straight(0)), 0.8, (u) => (u > 0.4 && u < 0.5 ? 0.15 : 0));
		expect([f.done, f.flaws]).toEqual([1, 1]);
		const hasty = new Furrow(0, straight(0));
		expect(hasty.step(DT, 0.5, 0)).toBe('skips');
		expect(hasty.done).toBeLessThan(0.1);
	});
	it('asks less of one who knows the work', () => expect(straight(20)).toBeGreaterThan(straight(0) * 1.5));
	it('goes on where it was left', () => {
		expect(new Furrow(0.6, 0.05).takes(0.55, 0)).toBe(true);
		expect(new Furrow(0.6, 0.05).takes(0.1, 0)).toBe(false);
	});
});

describe('sowing', () => {
	const sow = (when: (s: Sowing) => boolean, level = 0) => {
		const s = new Sowing(level);
		for (let n = 0; n < 2000 && !s.finished; n++) {
			if (when(s)) s.drop();
			s.step(DT);
		}
		return s;
	};
	it('fills every hole for one who keeps time, in a few seconds', () => {
		let last = -1;
		const s = sow(({ at }) => at >= 0 && Math.floor(at) > last && ((last = Math.floor(at)), true));
		expect([s.sown, s.flaws]).toEqual([[1, 1, 1, 1, 1, 1], 0]);
	});
	it('leaves gaps for one who does not', () => {
		const none = sow(() => false);
		expect([none.sown.every((h) => !h), none.flaws]).toEqual([true, HOLES]);
		const s = new Sowing(0);
		while (s.at < 0.5) s.step(DT);
		expect(s.drop().sown).toBe(false);
	});
});

describe('watering', () => {
	it('soaks in, and drowns what is poured on for too long', () => {
		const b = sown('greens');
		const said = new Set<string>();
		let dry = 0;
		for (let t = 0; t < 3; t += DT) {
			said.add(pour(b, 2, DT));
			if (b.wet[2] < DAMP.low) dry += DT;
		}
		expect(said).toEqual(new Set(['soaks', 'drowns', 'full']));
		expect(dry).toBeLessThan(0.6);
		expect(b.wet[1]).toBe(0);
	});
});

describe('reaping', () => {
	const pull = (speed: number) => {
		const p = new Pull(draws(0));
		for (let t = 0; t < 6; t += DT) {
			const end = p.step(DT, speed * DT);
			if (end) return end;
		}
		return null;
	};
	it('comes to a steady pull, snaps to a jerk, and does not stir for a feeble one', () => expect([pull(0.4), pull(2), pull(0.05)]).toEqual(['comes', 'snaps', null]));
	it('brings what the row says for a full bed, less for a torn or gappy one, and never nothing', () => {
		for (const crop of CROPS) expect(brings(sown(crop, { holes: [2, 2, 2, 2, 2, 2] }))).toEqual({ ref: grows(crop).yield_ref, count: grows(crop).yield_per_tile });
		expect(brings(sown('greens', { holes: [3, 3, 3, 3, 3, 3] })).count).toBe(2);
		expect(brings(sown('greens', { holes: [3, 0, 0, 0, 0, 0] })).count).toBe(1);
	});
});
