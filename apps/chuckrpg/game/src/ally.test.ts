import { describe, expect, it } from 'vitest';
import { ask, bag, cures, hand, held, mends, said } from './ally';
import { ARROW, BROKEN, Pack } from './pack';

const well = { hurt: 0, free: false };

describe('the bag of an ally', () => {
	it('is kept with the things of the player', () => {
		const you = new Pack();
		bag(you.kept, 'ally 0').add(ARROW, 7);
		const again = new Pack(structuredClone(you.kept));
		expect(held(bag(again.kept, 'ally 0'))).toEqual([{ ref: ARROW, count: 7 }]);
		expect([held(bag(again.kept, 'ally 1')), again.count(ARROW)]).toEqual([[], 0]);
	});

	it('is emptied into the pack as far as there is room', () => {
		const you = new Pack();
		const theirs = bag(you.kept, 'ally 0');
		theirs.add(ARROW, 12);
		theirs.add('potion', 2);
		expect(hand(theirs, you)).toEqual([{ ref: ARROW, count: 12 }, { ref: 'potion', count: 2 }]);
		expect([held(theirs), you.count(ARROW), you.count('potion')]).toEqual([[], 12, 2]);
		while (you.fits('leather-vest')) you.add('leather-vest');
		while (you.fits(BROKEN)) you.add(BROKEN, 50);
		theirs.add('rations', 3);
		expect([hand(theirs, you), theirs.count('rations')]).toEqual([[], 3]);
	});
});

describe('speaking with an ally', () => {
	it('offers only what can be done', () => {
		const you = new Pack();
		const theirs = bag(you.kept, 'ally 0');
		expect(ask(well, theirs, you).answers).toEqual(['trade']);
		you.add('potion');
		you.add('wall-torch');
		expect(ask(well, theirs, you).answers).toEqual(['trade']);
		theirs.add(BROKEN, 2);
		const { answers, talk } = ask({ hurt: 0.6, free: true }, theirs, you);
		expect(answers).toEqual([{ gives: 'potion' }, 'torch', 'trade']);
		expect(talk.choices.map(([key]) => key)).toEqual(['1', '2', '3', 'E']);
		expect(talk.line).toContain('2 broken arrows');
		expect([said({ ref: ARROW, count: 1 }), said({ ref: 'rations', count: 1 }), said({ ref: 'coin', count: 3 })]).toEqual(['an arrow', 'rations', '3 coins']);
	});

	it('gives what heals least first', () => {
		const you = new Pack();
		for (const ref of ['vitality-potion', 'potion', 'bandage', 'rations'] as const) you.add(ref);
		const all = cures(you).map(mends);
		expect(all.length).toBe(4);
		expect(all).toEqual([...all].sort((a, b) => a - b));
		expect(all.at(-1)).toBe(1);
	});
});
