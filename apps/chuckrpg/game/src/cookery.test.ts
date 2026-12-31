import { describe, expect, it } from 'vitest';
import { Baking, GOLDEN, Milling, Packing, Roasting, Smoking, Stewing, cooks, wayOf } from './cookery';
import { action, actions } from './skill';
import { IDLE, spotless, type Asks, type Work } from './work';

const DT = 1 / 60;
const cook = (ref: string) => action('cooking', ref as Parameters<typeof action>[1]);

/** Works at it until it is done or lost, or for a minute and a half. Returns how long that took. */
function works<W extends Work>(w: W, hand: (w: W, t: number) => Partial<Asks>): number {
	let t = 0;
	for (; t < 90 && !w.finished && !w.lost; t += DT) w.step(DT, { ...IDLE, ...hand(w, t) });
	return t;
}
/** Holds what is over the fire down to it, and turns it as each side comes to gold. */
const watched = (w: Roasting): Partial<Asks> => ({ holds: true, turns: w.sides[w.at] >= GOLDEN - 0.05 });

describe('cooking over the fire', () => {
	it('is done without a fault by whoever turns it in time, in seconds and not a minute', () => {
		for (const ref of ['roast-meat', 'cook-salmon', 'cook-shrimp', 'cook-trout', 'cook-perch', 'fry-egg', 'fry-truffled-eggs']) {
			const a = cook(ref);
			const w = new Roasting(a, a.required_level, () => 0.3);
			const t = works(w, watched);
			expect([ref, spotless(w)]).toEqual([ref, true]);
			expect(t, ref).toBeGreaterThan(2);
			expect(t, ref).toBeLessThan(20);
		}
	});

	it('is burnt by whoever never turns it, and slow for whoever holds it back', () => {
		const burnt = new Roasting(cook('roast-meat'), 0, () => 0.3);
		works(burnt, () => ({ holds: true }));
		expect([burnt.lost, burnt.finished]).toEqual([true, false]);
		const [near, back] = [true, false].map((holds) => works(new Roasting(cook('cook-salmon'), 1, () => 0.3), (w) => ({ ...watched(w), holds })));
		expect(back).toBeGreaterThan(near * 2);
	});

	it('forgives a practised hand more', () => {
		const [low, high] = [0, 9].map((level) => new Roasting(cook('roast-meat'), level).band);
		expect(high.high - high.low).toBeGreaterThan(low.high - low.low);
	});
});

describe('smoking', () => {
	it('is done by whoever follows the smoke, and spoilt by whoever stays where it was', () => {
		const good = new Smoking(cook('smoke-salmon'), 3, () => 0.2);
		works(good, (w) => ({ across: w.smoke }));
		expect(spotless(good)).toBe(true);
		const bad = new Smoking(cook('smoke-salmon'), 3, () => 0.2);
		works(bad, () => ({ across: 0 }));
		expect(bad.lost).toBe(true);
	});
});

describe('a stew', () => {
	const drops = (at: number[]) => (w: Stewing, t: number): Partial<Asks> => {
		const next = w.parts.findIndex((p, k) => !p.in && t >= at[k]);
		return { answers: next < 0 ? null : next + 1, strikes: w.stuck > 0.7 };
	};

	it('is good if the hardest goes in first and all is tender together', () => {
		const w = new Stewing(cook('simmer-stew'), 8);
		expect(w.parts.map((p) => p.ref)).toEqual(['meat', 'carrot', 'greens']);
		works(w, drops([0, 4, 7.5]));
		expect(spotless(w)).toBe(true);
	});

	it('is as good of what the woods give', () => {
		const w = new Stewing(cook('simmer-forest-soup'), 4);
		expect(w.parts.map((p) => p.ref)).toEqual(['porcini', 'carrot', 'herb']);
		works(w, drops([0, 3.5, 7.5]));
		expect(spotless(w)).toBe(true);
	});

	it('goes to mush if all is put in at once, and catches if it is left', () => {
		const mush = new Stewing(cook('simmer-stew'), 8);
		works(mush, drops([0, 0, 0]));
		expect(mush.flaws).toBeGreaterThan(0);
		const caught = new Stewing(cook('simmer-stew'), 8);
		works(caught, (w, t) => ({ ...drops([0, 4, 7.5])(w, t), strikes: false }));
		expect(caught.lost).toBe(true);
	});
});

describe('the quern', () => {
	it('turns quicker for a hand in time with it, and jolts for one that only pushes', () => {
		const good = new Milling(cook('mill-flour'), 0);
		let most = 0;
		works(good, (w) => ((most = Math.max(most, w.rate)), { strikes: Math.abs(w.turn - 0.75) < 0.03 }));
		expect([spotless(good), most > 1]).toEqual([true, true]);
		const bad = new Milling(cook('mill-flour'), 0);
		works(bad, () => ({ strikes: true }));
		expect(bad.lost).toBe(true);
	});
});

describe('a loaf', () => {
	it('is judged by its crust, however hot the fire is', () => {
		for (const heat of [0, 0.5, 1]) {
			const w = new Baking(cook('bake-bread'), 5, () => heat);
			works(w, ({ sides: [a, b], at }) => ({ turns: at === 0 && a > GOLDEN * 0.75, strikes: Math.min(a, b) > GOLDEN - 0.1 }));
			expect(spotless(w)).toBe(true);
		}
	});

	it('goes back if it is pale, and is lost if it is left', () => {
		const w = new Baking(cook('bake-bread'), 5, () => 0.5);
		expect(w.step(DT, { ...IDLE, strikes: true })).toBe('pale');
		expect(w.finished).toBe(false);
		works(w, () => ({}));
		expect(w.lost).toBe(true);
	});
});

describe('every way of cooking', () => {
	it('is given to each thing the rows have cooked', () => {
		for (const a of actions('cooking')) expect(cooks(a, 0), a.ref).toBeInstanceOf({ spit: Roasting, pan: Roasting, smoke: Smoking, pot: Stewing, oven: Baking, quern: Milling, packs: Packing }[wayOf(a)]);
		const w = new Packing();
		works(w, () => ({ strikes: true }));
		expect([w.finished, w.done]).toEqual([true, 1]);
	});
});
