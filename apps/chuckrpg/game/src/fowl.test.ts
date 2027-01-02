import { describe, expect, it } from 'vitest';
import { dice } from './dungeon';
import { KINDS, LONG, fowl, heads, live, round, stands, type Kind, type Land, type Name, type Round } from './fowl';
import { rig } from './rig.fixture';

const names = Object.keys(KINDS) as Name[];
/** A shore: dry where x is less than 0, and deeper the further out from there. */
const deep = (x: number) => Math.min(1, Math.max(0, x * 0.2));
const land = (of: Kind): Land => ({
	ground: (x) => -deep(x),
	deep,
	fits: (x) => deep(x) <= of.wades || of.swims > 0,
	goal: (from, threat) => ({ x: -10, z: (threat?.z ?? from.z) + 18 }),
	clears: () => true,
});
const rolls = (seed: number) => {
	const d = dice(seed);
	return () => d(4096) / 4096;
};

describe.each(names)('a %s', (name) => {
	const of: Kind = KINDS[name];

	it('has clips as long as they are taken to be', async () => {
		const model = await rig(name);
		for (const [clip, long] of Object.entries(LONG)) expect(model.clip(clip).duration, clip).toBeCloseTo(long, 1);
	});

	it('walks, stands and flies for minutes with no jump, and is never where it cannot be', () => {
		const random = rolls(5);
		const l = land(of);
		const b = fowl(of, { x: -1, z: 0 }, l, random);
		const did = new Set<string>();
		for (let i = 0; i < 60 * 240; i++) {
			const { x, y, z } = b;
			live(b, 1 / 60, l, random);
			did.add(b.mode);
			expect(Math.hypot(b.x - x, b.z - z) * 60, 'along').toBeLessThan(b.mode === 'fly' ? of.flies * 2 : 1.2);
			expect(Math.abs(b.y - y) * 60, 'up').toBeLessThan(9);
			if (b.mode === 'fly') continue;
			expect(l.fits(b.x, b.z)).toBe(true);
			expect(Math.abs(b.y - stands(of, l, b.x, b.z))).toBeLessThan(0.16);
		}
		expect([...did].sort()).toEqual(['fly', 'stand', 'walk']);
	});

	it('gets up from where it stands and comes down to where it will with no jump, out of water and into it', () => {
		const most = of.swims ? 5 : of.wades * 4.5;
		for (const [from, to] of [[most, most], [most, -10], [-3, most], [-3, -10]]) {
			const l = { ...land(of), goal: () => ({ x: to, z: 18 }) };
			const b = fowl(of, { x: from, z: 0 }, l, rolls(3));
			live(b, 0, l, rolls(3), { x: from, z: -1, speed: 1 });
			expect(b.mode).toBe('fly');
			const ys = [b.y];
			for (let i = 0; i < 60 * 20 && b.mode === 'fly'; i++) (live(b, 1 / 60, l, rolls(3)), ys.push(b.y));
			expect(b.mode).toBe('stand');
			const steps = ys.slice(1).map((y, i) => Math.abs(y - ys[i]));
			for (const s of [...steps.slice(0, 3), ...steps.slice(-3)]) expect(s, `an end from ${from} to ${to}`).toBeLessThan(0.02);
			expect(Math.max(...steps)).toBeLessThan(9 / 60);
		}
	});

	it('bends to the side that is clear, and flies straight if neither is', () => {
		const bend = (clears: Land['clears']) => {
			const l = { ...land(of), clears };
			const b = fowl(of, { x: -1, z: 0 }, l, rolls(3));
			live(b, 0, l, rolls(3), { x: -1, z: -1, speed: 1 });
			return b.trip!.wide;
		};
		const wide = bend(() => true);
		expect(Math.abs(wide)).toBeGreaterThan(0.1);
		expect(bend((t) => t.wide * wide < 0)).toBe(-wide);
		expect(bend(() => false)).toBe(0);
	});

	it('is off when someone comes near, sooner if they run, and lands where it meant to', () => {
		const random = rolls(7);
		const l = land(of);
		const near = (of.shy.slow + of.shy.fast) / 2;
		const b = fowl(of, { x: -1, z: 0 }, l, random);
		live(b, 1 / 60, l, random, { x: -1, z: -near, speed: 1 });
		expect(b.mode).not.toBe('fly');
		live(b, 1 / 60, l, random, { x: -1, z: -near, speed: 6 });
		expect(b.mode).toBe('fly');
		const { to } = b.trip!;
		for (let i = 0; i < 60 * 20 && b.mode === 'fly'; i++) live(b, 1 / 60, l, random);
		expect([b.x, b.z]).toEqual([to.x, to.z]);
	});
});

describe('one that stays up', () => {
	const r: Round = { x: 3, z: 4, low: 10, wide: 9, rises: 3, bends: 0.8, speed: 9, phase: 1 };
	it('goes round for ever, neither low nor far off, and faces where it goes', () => {
		for (let t = 0; t < 300; t += 0.05) {
			const [a, b, h] = [round(r, t), round(r, t + 0.05), heads(r, t)];
			expect(a.y).toBeGreaterThanOrEqual(r.low);
			expect(Math.hypot(a.x - r.x, a.z - r.z)).toBeLessThan(r.wide * 1.7);
			const fast = Math.hypot(b.x - a.x, b.z - a.z) / 0.05;
			expect(fast).toBeLessThan(35);
			expect(Math.cos(Math.atan2(b.x - a.x, b.z - a.z) - h.yaw)).toBeGreaterThan(0.6);
		}
	});
});
