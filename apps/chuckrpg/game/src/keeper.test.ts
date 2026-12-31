import { describe, expect, it } from 'vitest';
import { PRICE, greet, paid } from './keeper';

const keys = (...of: Parameters<typeof greet>) => greet(...of).choices.map(([key]) => key);

describe('the keeper', () => {
	it('offers only as many as are dead and can be paid for', () => {
		expect(keys(0, 999)).toEqual(['E']);
		expect(keys(2, PRICE - 1)).toEqual(['E']);
		expect(keys(2, PRICE * 2 - 1)).toEqual(['1', 'E']);
		expect(keys(1, 999)).toEqual(['1', 'E']);
		expect(keys(2, PRICE * 2)).toEqual(['1', '2', 'E']);
	});
	it('says who is left', () => {
		expect(paid(1, 1).line).toContain('other stays');
		expect(paid(2, 0).line).toContain('Nobody');
	});
});
