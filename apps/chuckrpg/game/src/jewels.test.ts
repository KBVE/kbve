import { describe, expect, it } from 'vitest';
import { recipes } from './craft';
import { CLOSES, Plaiting, Rounding, Setting, craftOf } from './jewels';
import type { Action } from './skill';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const all = [...recipes('smithing', 'workbench'), ...recipes('leatherworking', 'workbench')].filter(craftOf);
const of = (how: string): Action[] => all.filter((a) => craftOf(a) === how);

it('makes every ring and necklace there is, and rope, each its own way', () => {
	expect(all.map((a) => a.outputs![0].item_ref).sort()).toEqual(['amber-pendant', 'bone-ring', 'iron-band', 'knucklebone-necklace', 'rope', 'sapphire-ring', 'silver-ring', 'wolf-tooth-necklace']);
	expect(recipes('smithing', 'workbench').every(craftOf)).toBe(true);
});

describe('rounding a band', () => {
	it('is round for whoever strikes each high spot as it comes by', () => {
		for (const a of of('round'))
			for (let seed = 1; seed < 15; seed++) {
				const w = new Rounding(a, a.required_level, dice(seed));
				let [t, struck] = [0, 0];
				for (; t < 90 && !w.finished && !w.spoiled; t += DT) {
					w.step(DT);
					if (t - struck > 0.25 && w.spots.some((s) => s.high && Math.abs(w.from(s.at)) < w.near * 0.7)) [struck] = [t, w.strike()];
				}
				expect([w.spotless, t < 40], a.ref).toEqual([true, true]);
			}
	});
	it('is spoiled for whoever only hammers', () => {
		const w = new Rounding(of('round')[0], 0, dice(4));
		for (let t = 0; t < 10 && !w.spoiled; t += DT) {
			w.step(DT);
			if (Math.floor(t / 0.3) !== Math.floor((t - DT) / 0.3)) w.strike();
		}
		expect(w.spoiled).toBe(true);
	});
});

describe('setting a stone', () => {
	it('holds it for whoever always closes the claw it leans to', () => {
		for (const a of of('set'))
			for (let seed = 1; seed < 30; seed++) {
				const w = new Setting(a, a.required_level, dice(seed));
				for (let n = 0; n < 40 && !w.finished && !w.spoiled; n++) {
					const { x, y } = w.lean;
					const open = w.shut.map((s, k) => ({ s, k, by: w.way(k).x * x + w.way(k).y * y })).filter((c) => c.s < CLOSES).sort((p, q) => q.by - p.by || p.s - q.s);
					w.press(open[0].k);
				}
				expect(w.spotless, `${a.ref} ${seed}`).toBe(true);
			}
	});
	it('jumps out for whoever goes round them one after another', () => {
		for (const a of of('set')) {
			const w = new Setting(a, a.required_level, dice(2));
			for (let n = 0; n < 40 && !w.finished && !w.spoiled; n++) w.press(n % w.claws);
			expect(w.spoiled, a.ref).toBe(true);
		}
	});
	it('scratches it to close a claw that is closed', () => {
		const w = new Setting(of('set')[0], 0, dice(2));
		w.shut.fill(CLOSES);
		expect(w.press(0)).toBe('scratches');
	});
});

describe('plaiting a cord', () => {
	const [a] = of('plait');
	it('lies even for whoever goes by the pattern, from either side', () => {
		const sides = new Set<boolean>();
		for (let seed = 1; seed < 20; seed++) {
			const w = new Plaiting(a, a.required_level, dice(seed));
			while (!w.finished && !w.spoiled) {
				const left = w.strands[0] === w.wants[w.laid];
				sides.add(left);
				w.step(0.4);
				expect(w.cross(left)).toBe('lies');
			}
			expect(w.spotless).toBe(true);
		}
		expect(sides.size).toBe(2);
	});
	it('tangles for whoever does not look, and goes slack for whoever waits', () => {
		let spoiled = 0;
		for (let seed = 1; seed < 20; seed++) {
			const w = new Plaiting(a, a.required_level, dice(seed));
			for (let n = 0; n < 40 && !w.finished && !w.spoiled; n++) w.cross(n % 2 === 0);
			spoiled += Number(w.spoiled);
		}
		expect(spoiled).toBeGreaterThan(12);
		const w = new Plaiting(a, a.required_level, dice(1));
		let slack = 0;
		for (let t = 0; t < 60 && !w.spoiled; t += DT) slack += Number(w.step(DT) !== null);
		expect([slack, w.laid]).toEqual([3, 0]);
	});
});
