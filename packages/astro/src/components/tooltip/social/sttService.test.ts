import { describe, expect, it } from 'vitest';
import { nudgeInside } from './sttService';

describe('nudgeInside', () => {
	it('leaves a panel that fits where it is', () => {
		expect(nudgeInside(32, 288, 320)).toBe(0);
	});

	it('pulls a panel back from the right edge', () => {
		expect(nudgeInside(72, 328, 320)).toBe(-16);
	});

	it('pushes a panel back from the left edge', () => {
		expect(nudgeInside(-20, 236, 320)).toBe(28);
	});

	it('keeps the left edge of a panel too wide for the screen', () => {
		expect(nudgeInside(-10, 310, 300)).toBe(18);
	});
});
