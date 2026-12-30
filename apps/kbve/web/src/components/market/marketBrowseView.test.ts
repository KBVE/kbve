import { describe, expect, it } from 'vitest';
import type { Item } from '../dashboard/inventoryView';
import {
	browseSummary,
	cardHtml,
	enchantsHtml,
	filterRows,
	itemOptionsHtml,
	kindCounts,
	parseSell,
	sellable,
	watchEntry,
	type MarketListing,
} from './marketBrowseView';
import { itemIconHtml } from './itemIcon';
import type { ItemRef } from '@kbve/proto/wallet-schema';

const ref = (over: Partial<ItemRef> = {}): ItemRef => ({
	kind: 'mc_item',
	id: 'stone',
	qty: null,
	instance_id: null,
	nbt: null,
	...over,
});

const NOW = Date.parse('2026-11-22T12:00:00Z');
const inH = (h: number) => new Date(NOW + h * 3_600_000).toISOString();
const UUID = '0b6f3c1e-2a4d-4e5f-9a8b-7c6d5e4f3a2b';

const row = (over: Partial<MarketListing> = {}): MarketListing => ({
	listing_id: 1,
	seller_account: 'acct',
	item_ref: ref({ kind: 'mc_item', id: 'diamond_sword', qty: 1 }),
	currency: 'khash',
	buy_now_price: 500,
	min_bid: null,
	current_bid: null,
	expires_at: inH(24),
	created_at: inH(-1),
	...over,
});

const item = (over: Partial<Item> = {}): Item => ({
	item_id: UUID,
	kind: 'mc_item',
	ref: 'diamond',
	qty: 3,
	nbt: null,
	state: 'held',
	created_at: inH(-5),
	...over,
});

describe('kind filter', () => {
	const rows = [
		row({ listing_id: 1 }),
		row({ listing_id: 2, item_ref: ref({ kind: 'rareicon_item', id: 'gem' }) }),
		row({ listing_id: 3, item_ref: ref({ kind: 'store_item', id: 'badge' }) }),
		row({ listing_id: 4, item_ref: ref({ kind: '', id: '' }) }),
	];

	it('puts any kind that is neither game under Other', () => {
		expect(filterRows(rows, 'generic').map((r) => r.listing_id)).toEqual([3, 4]);
		expect(filterRows(rows, 'all')).toHaveLength(4);
		expect(kindCounts(rows)).toEqual({ all: 4, mc_item: 1, rareicon_item: 1, generic: 2 });
	});
});

describe('browseSummary', () => {
	it('counts buy-now, auctions and what closes within the hour', () => {
		const s = browseSummary(
			[row(), row({ buy_now_price: null, min_bid: 10, expires_at: inH(0.5) }), row({ min_bid: 5, expires_at: inH(-1) })],
			NOW,
		);
		expect(s).toEqual({ live: 3, buyNow: 2, auctions: 2, closing: 1 });
	});
});

describe('cardHtml', () => {
	it('links the listing, names the item and shows the prices and time left', () => {
		const html = cardHtml(row({ current_bid: 120, min_bid: 100 }), false, NOW);
		expect(html).toContain('href="/market/listing/?id=1"');
		expect(html).toContain('Diamond sword');
		expect(html).toContain('500 KHash');
		expect(html).toContain('Top bid');
		expect(html).toContain('1d 0h left');
		expect(html).not.toContain('data-urgent');
		expect(html).toContain('aria-pressed="false"');
	});

	it('marks a card closing within the hour and a watched star', () => {
		const html = cardHtml(row({ expires_at: inH(0.25), buy_now_price: null, min_bid: 50 }), true, NOW);
		expect(html).toContain('data-urgent');
		expect(html).toContain('Opens at');
		expect(html).toContain('kbve-market__watch--on');
	});

	it('escapes what the seller wrote', () => {
		const html = cardHtml(row({ item_ref: ref({ kind: 'mc_item', id: '<b>x</b>' }) }), false, NOW);
		expect(html).not.toContain('<b>x</b>');
	});

	it('leaves the star off a ref the watch list cannot key', () => {
		expect(cardHtml(row({ item_ref: ref({ id: '' }) }), false, NOW)).not.toContain('data-mkt-watch');
		expect(watchEntry({ kind: 'mc_item', id: 7 })).toEqual({ kind: 'mc_item', ref: '7' });
	});
});

describe('enchantsHtml', () => {
	const ref = { enchants: [{ id: 'sharpness', level: 5 }, { id: 'binding_curse', level: 1 }] };

	it('counts them on a card and lists them on a listing', () => {
		expect(enchantsHtml(ref, true)).toContain('>2<');
		const full = enchantsHtml(ref, false);
		expect(full).toContain('Sharpness V');
		expect(full).toContain('kbve-enchant-chip--curse');
		expect(enchantsHtml({}, false)).toBe('');
	});
});

describe('itemIconHtml', () => {
	it('draws a Minecraft texture with the block texture as its fallback', () => {
		const html = itemIconHtml({ kind: 'mc_item', id: 'minecraft:Stone' }, 48);
		expect(html).toContain('textures/item/stone.png');
		expect(html).toContain('data-icon-next="https://mcasset.cloud/1.21.5/assets/minecraft/textures/block/stone.png"');
	});

	it('draws a lettered placeholder for other kinds', () => {
		expect(itemIconHtml({ kind: 'rareicon_item', id: 'gem' })).toContain('>R<');
	});
});

describe('parseSell', () => {
	const ok = { item: UUID, qty: '', buy: '500', min: '', duration: '3d' };

	it('builds the body with the expiry from the chosen duration', () => {
		const r = parseSell(ok, NOW);
		expect(r).toEqual({
			ok: true,
			body: { src_item_id: UUID, qty: null, buy_now_price: 500, min_bid: null, expires_at: inH(72) },
		});
	});

	it('refuses a missing item, no price, a bad number and more than is held', () => {
		expect(parseSell({ ...ok, item: '' }, NOW).ok).toBe(false);
		expect(parseSell({ ...ok, buy: '' }, NOW)).toEqual({ ok: false, error: 'Set a buy-now price, an opening bid, or both.' });
		expect(parseSell({ ...ok, buy: '1.5' }, NOW).ok).toBe(false);
		expect(parseSell({ ...ok, min: '-3' }, NOW).ok).toBe(false);
		expect(parseSell({ ...ok, qty: '4' }, NOW, item())).toEqual({ ok: false, error: 'You hold 3 of these.' });
		expect(parseSell({ ...ok, qty: '2' }, NOW, item()).ok).toBe(true);
	});
});

describe('sellable', () => {
	it('offers only held rows, by name, and marks the one asked for', () => {
		const items = sellable([
			item({ item_id: 'b', ref: 'stone' }),
			item({ item_id: 'c', ref: 'apple', state: 'listing_escrow' }),
			item({ item_id: 'a', ref: 'bread', qty: 1 }),
		]);
		expect(items.map((i) => i.item_id)).toEqual(['a', 'b']);
		const html = itemOptionsHtml(items, 'b');
		expect(html).toContain('<option value="b" selected>Stone × 3</option>');
		expect(html).toContain('<option value="a">Bread</option>');
	});
});
