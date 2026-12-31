import { describe, expect, it } from 'vitest';
import { craftOf } from './jewels';
import { MINED } from './vein';
import { actions, level, needs } from './skill';
import { gives, teaches, wants } from './craft';
import { salvages } from './salvage';
import { Forging, HOLD, PLACES, Smelting, opened, packs, recipes, smith } from './smithing';

const DT = 1 / 60;

/** Pushes the bellows whenever the fire is under the middle of the band. */
function smelts(ref: string, at: number, push: (s: Smelting) => boolean) {
	const s = new Smelting(smith(ref), at);
	let [t, since] = [0, 1];
	for (; t < 60 && !s.finished && !s.slag; t += DT) {
		since += DT;
		if (since > 0.4 && push(s)) [since] = [0, s.push()];
		s.step(DT);
	}
	return { s, t };
}

describe('what a smith makes', () => {
	it('is smelted from ore that is mined here, and forged from what is smelted', () => {
		expect(recipes('forge').map((a) => a.ref)).toEqual(['smelt-copper-bar', 'burn-charcoal', 'char-branches', 'smelt-bronze-bar', 'smelt-iron-bar', 'pitch-fire-flask', 'smelt-crystal-bar']);
		const forged = recipes('anvil').map((a) => a.ref);
		expect(forged).toEqual(expect.arrayContaining(['forge-pickaxe', 'forge-iron-sword', 'forge-iron-gauntlets', 'forge-chain-mail']));
		const ores = MINED;
		for (const a of recipes('forge').filter((a) => a.ref.startsWith('smelt-'))) for (const { item_ref } of a.inputs!) expect(ores.has(item_ref) || item_ref === 'iron-bar', item_ref).toBe(true);
		expect(actions('smithing').filter((a) => a.outputs && !craftOf(a) && ![...recipes('forge'), ...recipes('anvil'), ...salvages('smithing')].includes(a))).toEqual([]);
	});

	it('packs a hundred of a thing into one, which opens into as many again', () => {
		for (const [ref, of] of [['quiver', 'arrow'], ['gold-bar', 'coin']] as const) {
			const a = recipes('anvil').find((r) => r.outputs![0].item_ref === ref)!;
			expect([packs(a), a.inputs![0], opened(ref)]).toEqual([true, { item_ref: of, quantity: 100 }, { ref: of, count: 100 }]);
		}
		expect([opened('stone-block'), opened('iron-bar'), packs(smith('forge-pickaxe'))]).toEqual([null, null, false]);
	});

	it('begins at the first level, and has something new to teach whoever has learned the last', () => {
		const all = [...recipes('forge'), ...recipes('anvil')];
		expect(all.filter((a) => !a.required_level).length).toBeGreaterThan(0);
		for (let n = 0; n < 20; n++) expect(all.some((a) => a.required_level <= n && teaches(a, n, false) > 0)).toBe(true);
		expect(level('smithing', needs('smithing', 5))).toBe(5);
	});

	it('says what is wanting, and no more than that', () => {
		const have: Record<string, number> = { 'iron-ore': 3 };
		expect(wants(smith('smelt-iron-bar'), (ref) => have[ref] ?? 0)).toEqual([{ ref: 'coal', count: 1 }]);
		expect(wants(smith('smelt-iron-bar'), () => 1)).toEqual([]);
	});

	it('teaches twice as much without a flaw, and nothing once outgrown', () => {
		const a = smith('smelt-copper-bar');
		expect([teaches(a, 0, false), teaches(a, 0, true), teaches(a, 10, true)]).toEqual([8, 16, 0]);
		expect(gives(a, 0, () => 0.001)).toEqual([{ ref: 'copper-bar', count: 1 }]);
		expect(gives(a, 9, () => 0.001)).toEqual([{ ref: 'copper-bar', count: 2 }]);
	});
});

describe('smelting', () => {
	it('is a clean bar for whoever keeps the heat in its band', () => {
		for (const { ref, required_level } of recipes('forge')) {
			const { s, t } = smelts(ref, required_level, ({ heat, band }) => heat < (band.low + band.high) / 2 - 0.05);
			expect(s.spotless).toBe(true);
			expect(t).toBeLessThan(15);
		}
	});

	it('never ends for whoever leaves the bellows, and is slag for whoever never stops', () => {
		const { s } = smelts('smelt-iron-bar', 10, () => false);
		expect([s.finished, s.slag, s.done]).toEqual([false, false, 0]);
		expect(smelts('smelt-iron-bar', 10, () => true).s.slag).toBe(true);
	});
});

describe('forging', () => {
	const drawn = (f: Forging, choose: (f: Forging) => number) => {
		for (let k = 0; k < 100 && !f.finished && !f.broken; k++) {
			if (!f.hot) f.reheat();
			f.strike(choose(f));
			f.cool(0.6);
		}
		return f;
	};
	const thickest = (f: Forging) => f.thick.indexOf(Math.max(...f.thick));

	it('can always be done without a flaw by hammering where it is thickest', () => {
		for (const a of recipes('anvil'))
			for (let k = 0; k < 40; k++) {
				const f = drawn(new Forging(a, a.required_level), thickest);
				expect(f.spotless).toBe(true);
				expect(f.heats).toBeLessThan(8);
			}
	});

	it('folds where one place is hammered far under the next, and breaks after so many flaws', () => {
		const f = new Forging(smith('forge-iron-sword'), 14, () => 0.5);
		f.reheat();
		expect([f.strike(0), f.strike(0)]).toEqual(['draws', 'folds']);
		const broken = drawn(new Forging(smith('forge-iron-sword'), 14, () => 0.5), () => 0);
		expect([broken.broken, broken.finished, broken.flaws]).toEqual([true, false, HOLD]);
	});

	it('does not move cold metal, and stays hot for longer under a better smith', () => {
		const lasts = (at: number) => {
			const f = new Forging(smith('forge-iron-sword'), at);
			f.reheat();
			let t = 0;
			for (; f.hot; t += DT) f.cool(DT);
			return t;
		};
		const f = new Forging(smith('forge-iron-sword'), 14);
		const was = [...f.thick];
		expect(f.strike(2)).toBe('cold');
		expect([f.thick, f.thick.length]).toEqual([was, PLACES]);
		expect(lasts(14)).toBeGreaterThan(2);
		expect(lasts(30)).toBeGreaterThan(lasts(14) * 1.3);
	});
});
