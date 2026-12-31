import { describe, expect, it } from 'vitest';
import { BEARS, cold, scald, temper } from './hilt';
import { Pack, SWORD } from './pack';

/** Holds a sword over a torch for some seconds, and says what is felt and when. */
function hold(seconds: number, over = true, heat = cold(), dt = 1 / 60) {
	const felt: [string, number][] = [];
	for (let i = 1; i <= Math.round(seconds / dt); i++) {
		const what = temper(heat, dt, over);
		if (what) felt.push([what, i * dt]);
	}
	return { heat, felt };
}

describe('a sword over a torch', () => {
	it('has a hot blade well before its hilt hurts, and warns before it burns', () => {
		const { heat, felt } = hold(2.7);
		expect(heat.blade).toBe(1);
		expect(felt).toEqual([]);
		const all = hold(6).felt;
		expect(all.map(([what]) => what)).toEqual(['warns', 'scalds']);
		expect(all[0][1]).toBeGreaterThan(3);
		expect(all[1][1] - all[0][1]).toBeGreaterThan(1);
	});

	it('takes as long at any frame rate, and stands still with the clock', () => {
		for (const dt of [1 / 30, 1 / 144]) expect(hold(6, true, cold(), dt).felt[1][1]).toBeCloseTo(5, 0);
		const { heat } = hold(3);
		const was = { ...heat };
		for (let i = 0; i < 100; i++) temper(heat, 0, true);
		expect(heat).toEqual(was);
	});

	it('is spared by letting go in time, and can be taken up once it has cooled', () => {
		const { heat } = hold(4);
		expect(hold(5, false, heat).felt).toEqual([]);
		const hot = { blade: 1, hilt: 1 };
		hold(1, false, hot);
		expect(hot.hilt).toBeGreaterThan(BEARS);
		hold(1.5, false, hot);
		expect(hot.hilt).toBeLessThan(BEARS);
	});

	it('costs one to three, and never the last of anyone', () => {
		expect([0, 0.5, 0.999].map((r) => scald(40, r))).toEqual([1, 2, 3]);
		expect([1, 2, 3].map((h) => scald(h, 0.999))).toEqual([0, 1, 2]);
	});
});

describe('a sword that was let go', () => {
	it('leaves the hand empty, for itself or for another', () => {
		const pack = new Pack();
		const iron = pack.disarm()!;
		expect([pack.sword, pack.disarm(), pack.edge]).toEqual([null, null, 1]);
		pack.add('crystal-sword');
		pack.wear(pack.grid.placed[0]);
		expect(pack.sword).toBe('crystal-sword');
		expect([pack.rearm(iron), pack.sword, pack.count('iron-sword')]).toEqual([true, 'crystal-sword', 1]);
		const crystal = pack.disarm()!;
		expect([pack.rearm(crystal), pack.worn.by_slot[SWORD]]).toEqual([true, crystal]);
	});
});
