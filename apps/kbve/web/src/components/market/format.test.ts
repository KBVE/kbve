import { describe, expect, it } from 'vitest';
import { wholeAmount } from './format';

describe('wholeAmount', () => {
	it('reads plain digits and groups of three', () => {
		for (const [s, n] of [['0', 0], [' 15 ', 15], ['1500', 1500], ['1,500', 1500], ['12,345,678', 12_345_678]] as const) expect(wholeAmount(s), s).toBe(n);
	});
	it('refuses what could mean another figure', () => {
		for (const s of ['', '1,5', '1,50', '1,5000', '1500,000', '0,500', ',500', '1,', '1.5', '1.500', '2 5', '1_0', '1_000', '-1', '1e3', '0x10', '9007199254740993'])
			expect(wholeAmount(s), s).toBeNull();
	});
});
