import { describe, expect, it } from 'vitest';
import { itemHtml, itemName, kindLabel, kinds, stats, visible, type Item } from './inventoryView';

const item = (id: string, over: Partial<Item> = {}): Item => ({
	item_id: id,
	kind: 'store_item',
	ref: 'founder-badge',
	qty: 1,
	nbt: {},
	state: 'held',
	created_at: '2026-11-01T00:00:00Z',
	...over,
});

const ITEMS = [
	item('a', { nbt: { title: 'Aeris drone kit' }, created_at: '2026-11-10T00:00:00Z' }),
	item('b', { kind: 'mc_item', ref: 'netherite_sword', qty: 3 }),
	item('c', { kind: 'mc_item', ref: 'shield', state: 'listing_escrow', created_at: '2026-10-01T00:00:00Z' }),
];

describe('inventoryView', () => {
	it('names an item by its title, else by its ref', () => {
		expect(itemName(ITEMS[0]!)).toBe('Aeris drone kit');
		expect(itemName(ITEMS[1]!)).toBe('Netherite sword');
	});

	it('labels known and unknown kinds', () => {
		expect(kindLabel('mc_item')).toBe('Minecraft');
		expect(kindLabel('grant_badge')).toBe('Grant badge');
		expect(kindLabel('osrs_item')).toBe('Osrs');
	});

	it('counts items, stacks, kinds and listings', () => {
		expect(stats(ITEMS)).toEqual({ items: 3, units: 5, kinds: 2, listed: 1 });
		expect(kinds(ITEMS)).toEqual([
			['mc_item', 2],
			['store_item', 1],
		]);
	});

	it('filters by kind, by listing and by every search word, newest first', () => {
		expect(visible(ITEMS, { kind: 'mc_item', query: '' }).map((i) => i.item_id)).toEqual(['b', 'c']);
		expect(visible(ITEMS, { kind: 'listed', query: '' }).map((i) => i.item_id)).toEqual(['c']);
		expect(visible(ITEMS, { kind: 'all', query: 'sword minecraft' }).map((i) => i.item_id)).toEqual(['b']);
		expect(visible(ITEMS, { kind: 'all', query: '' })[0]!.item_id).toBe('a');
	});

	it('marks a listed item and shows a stack size', () => {
		expect(itemHtml(ITEMS[2]!)).toContain('Listed');
		expect(itemHtml(ITEMS[1]!)).toContain('× 3');
		expect(itemHtml(item('x', { nbt: { title: '<i>' } }))).toContain('&lt;i&gt;');
	});
});
