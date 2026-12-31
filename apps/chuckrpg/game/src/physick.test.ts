import { describe, expect, it } from 'vitest';
import { Brewing, DRAUGHTS, shades } from './physick';
import { actions, action } from './skill';
import { IDLE, spotless, type Asks } from './work';

const DT = 1 / 60;
const all = actions('alchemy').filter((a) => a.facility_refs);
const apart = (a: readonly number[], b: readonly number[]) => Math.hypot(...a.map((v, k) => v - b[k]));

function brews(b: Brewing, hand: (b: Brewing) => Partial<Asks>): number {
	let t = 0;
	for (; t < 120 && !b.finished && !b.lost; t += DT) b.step(DT, { ...IDLE, ...hand(b) });
	return t;
}
/** Goes by the colours alone. */
const by = (b: Brewing): Partial<Asks> => (b.ground ? { strikes: apart(b.shade, b.wants) < 0.04 } : { holds: b.fine < 0.74 });

describe('a brew', () => {
	it('is spotless for whoever goes by the shade in the book', () => {
		for (const a of all) {
			const b = new Brewing(a, a.required_level, () => 0.4);
			const t = brews(b, by);
			expect([a.ref, spotless(b)]).toEqual([a.ref, true]);
			expect(t, a.ref).toBeGreaterThan(3);
			expect(t, a.ref).toBeLessThan(35);
		}
	});

	it('is brought to shades that can be told apart, the last its own', () => {
		for (const a of all) {
			const s = shades(a);
			expect(s.length, a.ref).toBe(a.inputs!.length);
			s.slice(1).forEach((c, k) => expect(apart(c, s[k]), a.ref).toBeGreaterThan(0.3));
			expect(s.at(-1)).toBe(DRAUGHTS[a.outputs![0].item_ref]);
		}
	});

	it('is spoilt by haste, and turns to mud if it is left', () => {
		const a = action('alchemy', 'brew-elixir');
		const hasty = new Brewing(a, 60, () => 0.4);
		brews(hasty, (b) => (b.ground ? { strikes: true } : by(b)));
		expect([hasty.lost, hasty.finished]).toEqual([true, false]);
		const left = new Brewing(a, 60, () => 0.4);
		brews(left, (b) => (b.ground ? {} : by(b)));
		expect(left.lost).toBe(true);
	});

	it('all but stands still off the flame', () => {
		const b = new Brewing(action('alchemy', 'brew-potion'), 0, () => 0.4);
		while (!b.ground) b.step(DT, { ...IDLE, ...by(b) });
		b.step(DT, { ...IDLE, turns: true });
		for (let t = 0; t < 1.5; t += DT) b.step(DT, IDLE);
		const was = b.x;
		for (let t = 0; t < 2; t += DT) b.step(DT, IDLE);
		expect([b.lit, b.x - was < 0.1]).toEqual([false, true]);
	});

	it('is bitter if it is ground to dust', () => {
		const b = new Brewing(action('alchemy', 'brew-potion'), 0);
		brews(b, (w) => ({ ...by(w), holds: true }));
		expect(b.flaws).toBeGreaterThan(0);
	});
});
