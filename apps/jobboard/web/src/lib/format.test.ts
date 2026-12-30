import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Gig } from '../api/types';
import {
	formatBudget,
	formatCredits,
	formatRate,
	relativeTime,
} from './format';

const budget = (budget_type: number, budget_min: number, budget_max: number) =>
	formatBudget({ budget_type, budget_min, budget_max, currency: 'USD' } as Gig);
const rate = (rate_min: number, rate_max: number) =>
	formatRate({ rate_min, rate_max, currency: 'USD' });

const credits = (
	budget_type: number,
	budget_min: number,
	budget_max: number,
	compact = false,
	currency = 'USD',
) =>
	formatCredits(
		{ budget_type, budget_min, budget_max, currency } as Gig,
		compact,
	);

afterEach(() => {
	vi.useRealTimers();
});

describe('the credits a budget contracts for', () => {
	it('is a million to the dollar', () => {
		expect(credits(1, 0, 100)).toBe('1,000,000 credits');
		expect(credits(1, 123456, 123456)).toBe('1,234,560,000 credits');
		expect(credits(2, 1000, 5000)).toBe('10,000,000–50,000,000 credits');
		expect(credits(2, 0, 5000)).toBe('Up to 50,000,000 credits');
		expect(credits(3, 3000, 3000)).toBe('30,000,000 credits/hr');
	});

	it('is short on a card only where that does not round it', () => {
		expect(credits(2, 320000, 600000, true)).toBe('3.2B–6B credits');
		expect(credits(1, 0, 123456, true)).toBe('1,234,560,000 credits');
	});

	it('is not named where the budget is not, or is not in dollars', () => {
		expect(credits(0, 1000, 5000)).toBeNull();
		expect(credits(2, 0, 0)).toBeNull();
		expect(credits(1, 0, 5000, false, 'EUR')).toBeNull();
	});
});

describe('money nobody named', () => {
	it('is not shown as zero', () => {
		for (const type of [1, 2, 3])
			expect(budget(type, 0, 0)).toBe('Budget not named');
		expect(rate(0, 0)).toBe('Rate not named');
	});

	it('shows the one end that was named', () => {
		expect(budget(1, 0, 5000)).toBe('$50');
		expect(budget(2, 0, 5000)).toBe('Up to $50');
		expect(budget(3, 0, 5000)).toBe('Up to $50/hr');
		expect(rate(0, 5000)).toBe('Up to $50/hr');
	});

	it('leaves named amounts and an undisclosed budget as they were', () => {
		expect(budget(2, 1000, 5000)).toBe('$10–$50');
		expect(budget(0, 1000, 5000)).toBe('Budget undisclosed');
		expect(rate(3000, 6000)).toBe('$30–$60/hr');
	});
});

describe('relativeTime', () => {
	it('counts from today', () => {
		vi.useFakeTimers({ now: Date.parse('2027-01-10T12:00:00Z') });
		expect(relativeTime('2027-01-07T12:00:00Z')).toBe('3d ago');
	});
});
