import { describe, expect, it } from 'vitest';
import { buildRows, compare, matches, monogram, readFilters, writeFilters } from './itemCatalog';

const entry = (id: string, data: Record<string, unknown>) => ({ id, data });

describe('buildRows', () => {
	const rows = buildRows([
		entry('index.mdx', { key: 0, name: 'ItemDB Index' }),
		entry('ice-shard-wand.mdx', {
			key: 743,
			name: 'Ice Shard Wand',
			rarity: 'common',
			type_flags: 513,
			buy_price: 9,
			tags: ['rareicon', 'item_ref:x'],
			description: 'A rod of pale ash.\nSecond line.',
		}),
		entry('meat.mdx', { key: 5, name: 'Meat', type_flags: 512 | 8, buy_price: 2, img: '/assets/items/food/meat.png' }),
	]);

	it('leaves the index out and reads each item’s facts', () => {
		expect(rows.map((r) => r.slug)).toEqual(['ice-shard-wand', 'meat']);
		expect(rows[0]).toMatchObject({ name: 'Ice Shard Wand', rarity: 'common', types: ['Weapon'], primary: 'Weapon', price: 9, games: ['rareicon'], blurb: 'A rod of pale ash.' });
	});

	it('names a filterable type before the broad combat flag, and keeps art', () => {
		expect(rows[1]).toMatchObject({ types: ['Food'], primary: 'Food', img: '/assets/items/food/meat.png', rarity: 'common' });
	});
});

describe('monogram', () => {
	it('takes two initials, or two letters of one word', () => {
		expect(monogram('Ice Shard Wand')).toBe('IS');
		expect(monogram('Excalibur')).toBe('EX');
		expect(monogram("Jared's Teddy Bear")).toBe('JT');
		expect(monogram('')).toBe('?');
	});
});

describe('matching', () => {
	const t = { name: 'Ice Shard Wand', rarity: 'common', types: 'Weapon Magic', games: 'rareicon', price: 9 };
	const f = readFilters('');

	it('takes every word of a search in any order, ignoring case and accents', () => {
		expect(matches(t, { ...f, q: 'wand ice' })).toBe(true);
		expect(matches(t, { ...f, q: 'ÍCE' })).toBe(true);
		expect(matches(t, { ...f, q: 'sword' })).toBe(false);
	});

	it('narrows by rarity, type and game together', () => {
		expect(matches(t, { ...f, rarity: 'common', type: 'Magic', game: 'rareicon' })).toBe(true);
		expect(matches(t, { ...f, type: 'Armor' })).toBe(false);
		expect(matches(t, { ...f, game: 'arpg' })).toBe(false);
		expect(matches(t, { ...f, rarity: 'epic' })).toBe(false);
	});

	it('sorts by name or by price either way', () => {
		const a = { ...t, name: 'Apple', price: 50 };
		const b = { ...t, name: 'Bread', price: 5 };
		expect([b, a].sort(compare('name')).map((x) => x.name)).toEqual(['Apple', 'Bread']);
		expect([a, b].sort(compare('price-asc')).map((x) => x.name)).toEqual(['Bread', 'Apple']);
		expect([b, a].sort(compare('price-desc')).map((x) => x.name)).toEqual(['Apple', 'Bread']);
	});
});

describe('filters in the URL', () => {
	it('round-trips and refuses values the page does not offer', () => {
		const f = readFilters('?q=wand&rarity=epic&type=Weapon&game=rareicon&sort=price-desc');
		expect(writeFilters(f)).toBe('?q=wand&rarity=epic&type=Weapon&game=rareicon&sort=price-desc');
		expect(readFilters('?rarity=ultra&type=Spaceship&game=x&sort=random')).toEqual({ q: '', rarity: '', type: '', game: '', sort: 'name' });
		expect(writeFilters(readFilters(''))).toBe('');
	});
});
