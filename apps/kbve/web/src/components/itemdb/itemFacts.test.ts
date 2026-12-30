import { describe, expect, it } from 'vitest';
import { buildBonuses, buildFacts, neighbours } from './itemFacts';
import { buildRows } from './itemCatalog';

describe('buildFacts', () => {
	it('lists only what the item declares, in reading order', () => {
		const facts = buildFacts({
			type_flags: 513,
			rarity: 'epic',
			buy_price: 200,
			sell_price: 50,
			weight: 1.5,
			grid: { width: 1, height: 2 },
			stackable: false,
			equipment: { slot: 'main_hand', max_durability: 300 },
			ref: 'ice-shard-wand',
		});
		expect(facts.map((f) => f.label)).toEqual(['Type', 'Rarity', 'Slot', 'Buy', 'Sell', 'Weight', 'Bag space', 'Stacks', 'Durability', 'Ref']);
		expect(facts.find((f) => f.label === 'Type')!.value).toBe('Weapon, Combat');
		expect(facts.find((f) => f.label === 'Rarity')).toEqual({ label: 'Rarity', value: 'Epic', href: '/itemdb/?rarity=epic' });
		expect(facts.find((f) => f.label === 'Sell')!.value).toBe('50 $KHash (25%)');
		expect(facts.find((f) => f.label === 'Bag space')!.value).toBe('1×2 (2 cells)');
	});

	it('gives a bare item a short table with no empty values', () => {
		const facts = buildFacts({});
		expect(facts).toEqual([{ label: 'Rarity', value: 'Common', href: '/itemdb/?rarity=common' }]);
	});
});

describe('buildBonuses', () => {
	it('merges item and equipment bonuses and drops the zeros', () => {
		expect(buildBonuses({ bonuses: { attack: 5, defense: 0 }, equipment: { bonuses: { magic_find: 1.5, cursed: true } } })).toEqual([
			{ label: 'Attack', value: '5' },
			{ label: 'Magic Find', value: '1.5' },
			{ label: 'Cursed', value: 'Yes' },
		]);
	});
});

describe('neighbours', () => {
	const rows = buildRows([
		{ id: 'b.mdx', data: { name: 'Bread', rarity: 'common' } },
		{ id: 'a.mdx', data: { name: 'Apple', rarity: 'common' } },
		{ id: 'x.mdx', data: { name: 'Xylo', rarity: 'epic' } },
		{ id: 'c.mdx', data: { name: 'Cheese', rarity: 'common' } },
		{ id: 'd.mdx', data: { name: 'Draft', rarity: 'common', drafted: true } },
	]);

	it('walks the tier by name and stops at its ends', () => {
		expect(neighbours(rows, 'b')).toMatchObject({ prev: { slug: 'a' }, next: { slug: 'c' } });
		expect(neighbours(rows, 'a').prev).toBeUndefined();
		expect(neighbours(rows, 'x')).toEqual({ prev: undefined, next: undefined });
		expect(neighbours(rows, 'd')).toEqual({});
	});
});
