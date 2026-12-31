import { describe, expect, it, vi } from 'vitest';
import type { ItemRarity } from '../types';

vi.mock('@kbve/itemdb-data', () => ({
	default: {
		items: [
			{
				ref: 'very-rare-sword',
				name: 'Very rare sword',
				type_flags: 1,
				rarity: 'very_rare',
			},
		],
	},
}));

import { getItemById } from './itemdb';

describe('item rarity', () => {
	it('preserves the very rare schema value', () => {
		const rarity: ItemRarity = 'very_rare';
		expect(getItemById('very-rare-sword')?.rarity).toBe(rarity);
	});
});
