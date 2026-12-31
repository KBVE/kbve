import { describe, expect, it } from 'vitest';
import { spelldb } from '../rows';
import { acts, ACTS } from './acts';

describe('what others are told someone does', () => {
	const game = () => ({ dig: { out: false, strikes: false }, hands: { move: null, touch: null, works: null }, legs: { kick: null }, life: { now: 100 }, rolls: null as object | null, spell: 'fireball', aims: { archer: { shows: 0 } } });

	it('has a roll once for each, however long it goes on', () => {
		const g = game();
		const did = acts(g as unknown as Parameters<typeof acts>[0]);
		expect(did()).toEqual({ act: 0, acts: 0, hurts: 0, spell: 0 });
		g.rolls = {};
		expect(did()).toEqual({ act: ACTS.roll, acts: 1, hurts: 0, spell: 0 });
		expect(did().acts).toBe(1);
		// The next may begin on the frame the last is over.
		g.rolls = {};
		expect(did().acts).toBe(2);
		g.rolls = null;
		expect(did().acts).toBe(2);
	});

	it('has the spell they cast by its spelldb key, until they draw a bow', () => {
		const g = game();
		const did = acts(g as unknown as Parameters<typeof acts>[0]);
		Object.assign(g.hands, { move: { name: 'cast' } });
		expect(did()).toEqual({ act: ACTS.cast, acts: 1, hurts: 0, spell: spelldb.fireball.key });
		g.hands.move = null;
		expect(did().spell).toBe(spelldb.fireball.key);
		g.aims.archer.shows = 0.2;
		expect(did().spell).toBe(0);
	});
});
