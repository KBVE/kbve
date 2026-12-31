import { describe, expect, it } from 'vitest';
import { FARE, WAGES, ask, knownOn, paidOn, settled, toward } from './clerk';

const keys = (paid: boolean, purse: number) => ask(paid, purse).choices.map(([k]) => k);

describe('the clerk of a lift', () => {
	it('asks for the fare only of who has it and has not paid', () => {
		expect(keys(false, FARE)).toEqual(['1', '2', '3', 'E']);
		expect(keys(false, FARE - 1)).toEqual(['2', '3', 'E']);
		expect(keys(true, FARE)).toEqual(['2', '3', 'E']);
		expect(ask(false, 2).line).toContain('2');
	});

	it('offers the wages only to whoever is owed them', () => {
		expect(ask(true, 0, 12).choices.find(([k]) => k === String(WAGES))?.[1]).toContain('12');
		expect(ask(true, 0, 0).choices.some(([k]) => k === String(WAGES))).toBe(false);
	});

	it('is owed nothing on a floor whose doors were opened before there was a fare', () => {
		expect(settled(new Set(), 1)).toBe(false);
		expect(settled(new Set([paidOn(1)]), 1)).toBe(true);
		expect(settled(new Set([knownOn(1)]), 1)).toBe(true);
		expect(settled(new Set([paidOn(0), knownOn(2)]), 1)).toBe(false);
	});

	it('looks after whoever stands before the window, and no further round than a neck goes', () => {
		expect(toward({ x: 0, z: 1 }, { x: 0, z: 0 })).toBe(0);
		expect(toward({ x: 0, z: 1 }, { x: -1, z: 0 })).toBeGreaterThan(0);
		expect(Math.abs(toward({ x: 0, z: 1 }, { x: 9, z: 0.9 }))).toBeLessThan(1);
	});
});
