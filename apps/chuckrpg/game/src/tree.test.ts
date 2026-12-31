import { describe, expect, it } from 'vitest';
import { DETAILS, KINDS, bole, fronds, grow, shape, sprays, twigs, widthAt } from './tree';

describe('a tree', () => {
	const all = KINDS.map((k) => grow(k));
	const TREES = KINDS.filter((k) => k.build !== 'bush');

	it('is the same each time it is grown, and others are not', () => {
		expect(grow(KINDS[0])).toEqual(all[0]);
		expect(grow({ ...KINDS[0], seed: 12 })).not.toEqual(all[0]);
	});

	it('has limbs that are thinner than what they leave, and never go into the ground', () => {
		for (const limbs of TREES.map((k) => grow(k)))
			for (const l of limbs) {
				expect(widthAt(l, 1)).toBeLessThanOrEqual(widthAt(l, 0));
				if (l.depth < 0) continue;
				expect(l.foot).toBeLessThan(limbs[0].foot);
				for (const p of l.points) expect(p.y).toBeGreaterThan(8);
			}
	});

	it('has its crown over its foot, and reaches to every side', () => {
		KINDS.forEach((k, i) => {
			if (k.dead || k.build === 'bush' || k.build === 'pine') return;
			const s = sprays(all[i], 8);
			const [x, z] = (['x', 'z'] as const).map((c) => s.reduce((sum, { at }) => sum + at[c], 0) / s.length);
			const wide = Math.max(...s.map(({ at }) => Math.hypot(at.x, at.z)));
			expect(Math.hypot(x, z)).toBeLessThan(wide * 0.35);
			const round = new Set(s.map(({ at }) => Math.floor(((Math.atan2(at.z, at.x) + Math.PI) / (Math.PI * 2)) * 7.999)));
			expect(round.size, `${k.seed}`).toBeGreaterThanOrEqual(7);
		});
	});

	it('comes to a point and widens downward to every side, if it is a pine', () => {
		for (const k of KINDS.filter((k) => k.build === 'pine')) {
			const tips = fronds(k, 140).map(({ tip }) => ({ y: tip.y, wide: Math.hypot(tip.x, tip.z), turn: Math.atan2(tip.z, tip.x) }));
			const high = Math.max(...tips.map((t) => t.y));
			const widest = (from: number, to: number) => Math.max(...tips.filter((t) => t.y >= high * from && t.y <= high * to).map((t) => t.wide));
			expect(widest(0.85, 1)).toBeLessThan(widest(0.45, 0.6));
			expect(widest(0.45, 0.6)).toBeLessThan(widest(0, 0.25));
			expect(Math.min(...tips.map((t) => t.y))).toBeGreaterThan(0);
			expect(new Set(tips.map((t) => Math.floor(((t.turn + Math.PI) / (Math.PI * 2)) * 7.999))).size).toBe(8);
		}
	});

	it('is as large as a tree', () => {
		TREES.forEach((k) => {
			const { position } = shape(k, DETAILS[0]);
			const high = Math.max(...Array.from(position).filter((_, i) => i % 3 === 1));
			expect(high).toBeGreaterThan(4);
			expect(high).toBeLessThan(22);
			expect(bole(k)).toBeGreaterThan(0.1);
			expect(bole(k)).toBeLessThan(0.7);
		});
	});

	it('has leaves near the ground and to every side, and is no higher than it is wide, if it is a bush', () => {
		for (const k of KINDS.filter((k) => k.build === 'bush'))
			for (const { twigs: [many, , long] } of DETAILS) {
				const tips = twigs(k, many, long).map(({ tip }) => tip);
				const [low, high] = [Math.min(...tips.map((t) => t.y)), Math.max(...tips.map((t) => t.y))];
				const wide = Math.max(...tips.map((t) => Math.hypot(t.x, t.z)));
				expect(low).toBeLessThan(high * 0.3);
				expect(high).toBeLessThan(2 * wide);
				expect(new Set(tips.map((t) => Math.floor(((Math.atan2(t.z, t.x) + Math.PI) / (Math.PI * 2)) * 7.999))).size).toBe(8);
			}
	});

	it('is dark within and light at its tips, if it is a bush', () => {
		for (const k of KINDS.filter((k) => k.build === 'bush')) {
			const { lie, grain } = shape(k, DETAILS[0]);
			const light = (at: number) => {
				const all = Array.from({ length: lie.length / 2 }, (_, i) => i).filter((i) => lie[i * 2] >= 0 && lie[i * 2 + 1] === at);
				return all.reduce((sum, i) => sum + grain[i * 3 + 1], 0) / all.length;
			};
			expect(light(0)).toBeLessThan(light(1) * 0.3);
		}
	});

	it('has all its wood before its leaves, which are drawn another way', () => {
		for (const k of KINDS)
			for (const d of DETAILS) {
				const { index, lie } = shape(k, d);
				const leaf = Array.from(index, (i) => lie[i * 2] >= 0);
				const first = leaf.indexOf(true);
				expect(first < 0, `${k.seed}`).toBe(!!k.dead);
				if (first >= 0) expect(leaf.slice(first).every(Boolean) && first % 3 === 0, `${k.seed}`).toBe(true);
			}
	});

	it('costs less the further off it is', () => {
		const most = [6400, 1700];
		for (const k of KINDS) DETAILS.forEach((d, i) => expect(shape(k, d).index.length / 3, `${k.seed} ${i}`).toBeLessThan(most[i]));
	});
});
