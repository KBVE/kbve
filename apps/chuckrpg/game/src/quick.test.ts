import { describe, expect, it } from 'vitest';
import { NINE, Wheel, put, quick, step } from './quick';
import { SPELLS } from './sorcery';

describe('the spells at the number keys', () => {
	it('are the first there are in a save that says nothing of them', () => {
		expect(quick()).toEqual(SPELLS.slice(0, NINE));
	});

	it('come back as they were, without what there is no more, what is there twice, or more than nine', () => {
		const all = quick();
		all[3] = null;
		expect(quick(JSON.parse(JSON.stringify(all)))).toEqual(all);
		expect(quick(['heal', 'gone', 'heal', null, 'rally'])).toEqual(['heal', null, null, null, 'rally', null, null, null, null]);
		expect(quick([...SPELLS])).toHaveLength(NINE);
	});

	it('change places when one is put where another is', () => {
		const all = quick();
		expect(put(all, 'rally', 2)[2]).toBe('rally');
		const swapped = put(all, all[5]!, 0);
		expect([swapped[0], swapped[5]]).toEqual([all[5], all[0]]);
		expect(put(all, all[4]!, 4)).toEqual(all);
	});

	it('are gone through round and round, past the empty ones', () => {
		const all = quick(['heal', null, 'rally']);
		expect([step(all, 'heal', 1), step(all, 'rally', 1), step(all, 'heal', -1)]).toEqual(['rally', 'heal', 'rally']);
		expect([step(all, 'barrier', 1), step(all, 'barrier', -1)]).toEqual(['heal', 'rally']);
		expect(step(quick([]), 'heal', 1)).toBe('heal');
	});
});

describe('the wheel', () => {
	it('steps once for each notch, however small', () => {
		const w = new Wheel();
		expect([4, 4, -4].map((by, i) => w.turn(by, i * 300))).toEqual([1, 1, -1]);
		const fast = new Wheel();
		expect([120, 120, 120].map((by, i) => fast.turn(by, i * 40))).toEqual([1, 1, 1]);
	});

	it('steps now and then where it runs smoothly', () => {
		const w = new Wheel();
		const steps = Array.from({ length: 40 }, (_, i) => w.turn(10, i * 16)).reduce((a, b) => a + b, 0);
		expect(steps).toBeGreaterThanOrEqual(3);
		expect(steps).toBeLessThanOrEqual(5);
	});
});
