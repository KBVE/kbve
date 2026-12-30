import { describe, expect, it } from 'vitest';
import {
	bidRowHtml,
	endingSoonest,
	filterBids,
	filterListings,
	listingRowHtml,
	refName,
	summary,
	watchHref,
	watchRowHtml,
	type MyBid,
	type MyListing,
} from './marketProfileView';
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

const listing = (over: Partial<MyListing> = {}): MyListing => ({
	listing_id: 1,
	item_ref: ref({ kind: 'mc_item', id: 'acacia_door', qty: 3 }),
	currency: 'khash',
	buy_now_price: 500,
	min_bid: 100,
	current_bid: null,
	current_bid_account: null,
	buyer_account: null,
	listing_status: 'active',
	expires_at: inH(5),
	created_at: inH(-24),
	settled_at: null,
	...over,
});

const bid = (over: Partial<MyBid> = {}): MyBid => ({
	bid_id: 10,
	listing_id: 7,
	amount: 250,
	bid_status: 'active',
	placed_at: inH(-1),
	settled_at: null,
	escrow_ledger_id: 1,
	refund_ledger_id: null,
	...over,
});

describe('refName', () => {
	it('names an mc item by its ref', () => {
		expect(refName({ kind: 'mc_item', id: 'acacia_door' })).toBe('Acacia door');
	});
	it('prefers a title in nbt', () => {
		expect(refName({ kind: 'store_item', id: 'x', nbt: { title: 'Founder badge' } })).toBe('Founder badge');
	});
	it('falls back when the ref has no id', () => {
		expect(refName({})).toBe('Unknown item');
		expect(refName(null)).toBe('Unknown item');
	});
});

describe('summary', () => {
	it('counts live, sold, leading escrow, won and outbid', () => {
		const s = summary(
			[listing(), listing({ listing_id: 2, listing_status: 'sold' })],
			[bid(), bid({ bid_id: 11, amount: 50 }), bid({ bid_id: 12, bid_status: 'won' }), bid({ bid_id: 13, bid_status: 'outbid' })],
			4,
		);
		expect(s).toEqual({ live: 1, sold: 1, leading: 2, escrow: 300, won: 1, outbid: 1, watching: 4 });
	});
});

describe('filters', () => {
	it('orders live listings by closing time and past ones newest first', () => {
		const rows = [
			listing({ listing_id: 1, expires_at: inH(9) }),
			listing({ listing_id: 2, expires_at: inH(1) }),
			listing({ listing_id: 3, listing_status: 'expired', expires_at: inH(-30) }),
			listing({ listing_id: 4, listing_status: 'sold', settled_at: inH(-2) }),
		];
		expect(filterListings(rows, 'live').map((l) => l.listing_id)).toEqual([2, 1]);
		expect(filterListings(rows, 'past').map((l) => l.listing_id)).toEqual([4, 3]);
	});

	it('splits bids into leading, won and all', () => {
		const rows = [bid(), bid({ bid_id: 2, bid_status: 'won', placed_at: inH(-5) }), bid({ bid_id: 3, bid_status: 'outbid' })];
		expect(filterBids(rows, 'leading').map((b) => b.bid_id)).toEqual([10]);
		expect(filterBids(rows, 'won').map((b) => b.bid_id)).toEqual([2]);
		expect(filterBids(rows, 'all')).toHaveLength(3);
	});
});

describe('endingSoonest', () => {
	it('mixes live listings and leading bids, soonest first, skipping closed ones', () => {
		const out = endingSoonest(
			[listing({ expires_at: inH(5) }), listing({ listing_id: 2, expires_at: inH(-1) })],
			[bid(), bid({ bid_id: 2, listing_id: 8, bid_status: 'outbid' })],
			{
				7: { item_ref: ref({ kind: 'mc_item', id: 'diamond' }), listing_status: 'active', expires_at: inH(2), current_bid: 250 },
				8: { item_ref: ref({ kind: 'mc_item', id: 'stone' }), listing_status: 'active', expires_at: inH(1), current_bid: 900 },
			},
			NOW,
		);
		expect(out.map((e) => e.name)).toEqual(['Diamond', 'Acacia door']);
		expect(out[0].what).toBe('Your bid, 250 KHash');
	});
});

describe('row html', () => {
	it('escapes names and links the listing', () => {
		const html = listingRowHtml(listing({ item_ref: ref({ kind: 'store_item', id: 'x', nbt: { title: '<b>' } }) }));
		expect(html).toContain('&lt;b&gt;');
		expect(html).toContain('href="/market/listing/?id=1"');
		expect(html).toContain('Buy now 500 KHash, Opens at 100 KHash');
	});

	it('shows the new top bid on an outbid row', () => {
		const html = bidRowHtml(bid({ bid_status: 'outbid' }), {
			item_ref: ref({ kind: 'mc_item', id: 'diamond' }),
			listing_status: 'active',
			expires_at: inH(2),
			current_bid: 900,
		});
		expect(html).toContain('Diamond');
		expect(html).toContain('top bid now 900 KHash');
		expect(html).toContain('Outbid');
	});

	it('names a bid by its listing until the detail arrives', () => {
		expect(bidRowHtml(bid(), undefined)).toContain('Listing 7');
	});

	it('links a watched mc item to its page', () => {
		expect(watchHref({ kind: 'mc_item', ref: 'acacia_door' })).toBe('/mc/items/acacia-door/');
		expect(watchHref({ kind: 'other', ref: 'x' })).toBeNull();
		expect(watchRowHtml({ kind: 'mc_item', ref: 'acacia_door' })).toContain('data-mk-unwatch="mc_item"');
	});
});
