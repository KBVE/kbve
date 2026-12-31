import { describe, expect, it } from 'vitest';
import { BLADE, COSTS, DOWN, Guard, WARDS, type Ward } from './guard';
import { SHIELDS } from './shield';

const DT = 1 / 60;
const run = (g: Guard, by: Ward, seconds: number, blocking: boolean) => {
	for (let i = 0; i < Math.round(seconds / DT); i++) g.update(DT, blocking, by);
};
/** One that has been held up for so long. */
const up = (by: Ward, seconds = 2) => {
	const g = new Guard();
	run(g, by, seconds, true);
	return g;
};

describe('a guard', () => {
	it('stops blows, and gives way once it has taken as much as it can', () => {
		for (const by of [BLADE, ...Object.values(WARDS)]) {
			const g = up(by);
			const many = Math.ceil(by.much / COSTS.sword);
			const met = Array.from({ length: many }, () => g.meet(COSTS.sword, by));
			expect(met).toEqual([...Array(many - 1).fill('holds'), 'breaks']);
			expect(g.meet(COSTS.sword, by)).toBeNull();
		}
	});

	it('is down for a while after that, and then up again with a little left', () => {
		const g = up(BLADE);
		g.meet(BLADE.much, BLADE);
		run(g, BLADE, DOWN - 0.1, true);
		expect([g.meet(1, BLADE), g.broken > 0]).toEqual([null, true]);
		run(g, BLADE, 0.4, true);
		expect(g.broken).toBe(0);
		expect(g.left).toBeGreaterThan(0.1);
		expect(g.meet(1, BLADE)).not.toBeNull();
	});

	it('mends only while it is down', () => {
		const by = WARDS['round-shield'];
		const g = up(by);
		g.meet(COSTS.sweep, by);
		const { left } = g;
		run(g, by, 3, true);
		expect(g.left).toBe(left);
		run(g, by, 0.5, false);
		g.meet(1, by);
		run(g, by, 5, false);
		expect(g.left).toBe(1);
	});

	it('turns what comes just after it is up, at no cost, and only stops what comes later', () => {
		for (const by of [BLADE, ...Object.values(WARDS)]) {
			expect(up(by, by.rises - 0.04).meet(COSTS.sword, by)).toBeNull();
			const g = up(by, by.rises + by.times / 2);
			expect([g.meet(COSTS.sword, by), g.left]).toEqual(['turns', 1]);
			expect(up(by, by.rises + by.times + 0.06).meet(COSTS.sword, by)).toBe('holds');
		}
	});

	it('turns nothing for someone who raises it over and over', () => {
		const by = WARDS.buckler;
		const g = up(by);
		for (let i = 0; i < 5; i++) {
			run(g, by, 0.15, false);
			run(g, by, by.rises + 0.1, true);
			expect(g.meet(1, by)).toBe('holds');
		}
	});

	it('pays for a shove, but never with the last of it', () => {
		const by = WARDS.buckler;
		const g = up(by);
		let many = 0;
		while (g.spend(COSTS.shove, by)) many++;
		expect(many).toBeGreaterThan(2);
		expect([g.left > 0, g.broken]).toEqual([true, 0]);
	});
});

describe('shields', () => {
	it('each ward in their own way, and all better than a sword', () => {
		expect(Object.keys(WARDS).sort()).toEqual(Object.keys(SHIELDS).sort());
		for (const by of Object.values(WARDS)) {
			expect(by.much).toBeGreaterThan(BLADE.much);
			expect(by.wide).toBeLessThan(BLADE.wide);
		}
		const { buckler, 'kite-shield': kite, 'gold-plated-shield': gold } = WARDS;
		expect(buckler.times).toBe(Math.max(...Object.values(WARDS).map((w) => w.times)));
		expect(buckler.shoves).toBe(Math.min(...Object.values(WARDS).map((w) => w.shoves!)));
		expect([kite.rises > buckler.rises, kite.wide < buckler.wide, kite.walks < buckler.walks]).toEqual([true, true, true]);
		expect(gold.mends).toBe(Math.min(...Object.values(WARDS).map((w) => w.mends)));
	});

	it('are broken by a charge only if they are light', () => {
		const broken = Object.entries(WARDS).filter(([, by]) => up(by).meet(COSTS.charge, by) === 'breaks');
		expect(broken.map(([ref]) => ref)).toEqual(['buckler']);
	});
});
