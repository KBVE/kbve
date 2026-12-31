import { describe, expect, it } from 'vitest';
import { DAY } from '../clock';
import { mapdb } from '../rows';
import { VEINS, named } from '../vein';
import { BUSH, PICK } from '../claims';
import { Lodes } from './veins';

describe('the veins all share', () => {
	it('are told of by where they are, no two alike, and stay rubble for half a day', () => {
		expect(new Set(VEINS.map(named)).size).toBe(VEINS.length);
		for (const v of VEINS) expect(named(v)).toMatch(/^-?\d+,-?\d+$/);
		expect(mapdb['ore-seam'].respawn_time_secs).toBe(DAY / 2);
	});

	it('are heard of once, and nothing else is', () => {
		const lines = ['anew', '4\t700\tvein -12,40', '4\t217\tcage', '1\t2\t0,0,3'];
		const lodes = new Lodes();
		lodes.hear(lines.splice(0));
		expect([...lodes.take()]).toEqual([['-12,40', 700]]);
		expect(lodes.take().size).toBe(0);
	});

	it('are told of anew on joining, and what was said before is forgotten', () => {
		const lodes = new Lodes();
		lodes.hear(['4\t720\tvein 1,1']);
		lodes.hear(['anew', '4\t60\tvein 3,3']);
		expect([...lodes.take()]).toEqual([['3,3', 60]]);
	});

	it('are kept apart from what is picked, and that from the bushes', () => {
		const lines = ['4\t700\tvein 1,2', '4\t900\tpick p9.1,86.4/0.3', '4\t800\tpick s10,-20', '4\t600\tpick b10,-20'];
		const heard = [PICK, BUSH].map((of) => {
			const lodes = new Lodes(of);
			lodes.hear(lines);
			return Object.fromEntries(lodes.take());
		});
		expect(heard[0]).toMatchObject({ 'p9.1,86.4/0.3': 900, 's10,-20': 800 });
		expect(heard[1]).toEqual({ '10,-20': 600 });
	});
});
