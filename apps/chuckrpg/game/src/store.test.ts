import { describe, expect, it } from 'vitest';
import { Store } from './store';
import { feeds, heals, inspires } from './pack';
import { npcdb } from './rows';

describe('Store', () => {
	it('comes back only after a rest, and never past full', () => {
		const s = new Store(100, 20, 1);
		expect(s.spend(30)).toBe(true);
		s.update(0.5);
		expect(s.now).toBe(70);
		s.update(0.6);
		expect(s.now).toBeCloseTo(82);
		s.update(10);
		expect(s.now).toBe(100);
	});

	it('holds the energy and mana the player\'s row says', () => {
		expect(npcdb.wayfarer.stats).toMatchObject({ max_hp: 45, max_ep: 100, ep_regen: 20, max_mp: 50, mp_regen: 1 });
	});

	it('runs dry, and is refused when there is none', () => {
		const s = new Store(10, 1, 0);
		expect(s.spend(25)).toBe(true);
		expect(s.now).toBe(0);
		expect(s.spend(1)).toBe(false);
	});

	it('is filled only where some is missing', () => {
		const s = new Store(50, 1, 0);
		expect(s.fill(5)).toBe(false);
		s.spend(20);
		expect(s.fill(5)).toBe(true);
		expect(s.now).toBe(35);
	});
});

describe('food', () => {
	it('gives back what its row says: energy, health, or both', () => {
		expect([feeds('apple'), heals('apple')]).toEqual([0, 5]);
		expect(['green-apple', 'blue-apple', 'golden-apple'].map((ref) => [heals(ref), feeds(ref), inspires(ref)])).toEqual([[3, 30, 0], [3, 0, 8], [5, 30, 8]]);
		expect([feeds('cooked-chicken'), heals('cooked-chicken')]).toEqual([20, 10]);
		expect([feeds('rations'), heals('rations')]).toEqual([15, 8]);
		expect([feeds('potion'), heals('potion')]).toEqual([0, 15]);
	});
});
