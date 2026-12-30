import { describe, it, expect } from 'vitest';
import { enchantGroups } from './enchantGroups';

const e = (targets: string[], treasure = false, curse = false) => ({
	targets,
	treasure,
	curse,
});

describe('enchantGroups', () => {
	it('maps armor slots and wearables to armor', () => {
		expect(enchantGroups(e(['armor_feet']))).toEqual(['armor']);
		expect(enchantGroups(e(['wearable']))).toEqual(['armor']);
	});

	it('puts one enchant in every group its targets reach', () => {
		expect(enchantGroups(e(['weapon', 'digger']))).toEqual([
			'weapon',
			'tool',
		]);
		expect(enchantGroups(e(['trident', 'fishing_rod']))).toEqual([
			'ranged',
			'fishing',
		]);
	});

	it('adds treasure and curse from the flags, not the targets', () => {
		expect(enchantGroups(e(['armor'], true, true))).toEqual([
			'armor',
			'treasure',
			'curse',
		]);
	});

	it('leaves an untargeted enchant in no group', () => {
		expect(enchantGroups(e([]))).toEqual([]);
	});
});
