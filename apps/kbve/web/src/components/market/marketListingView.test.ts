import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import {
	bidHistoryHtml,
	bidRows,
	can,
	closesText,
	heroHtml,
	nextBid,
	parseBid,
	placedText,
	readId,
	type MarketListingDetail,
} from './marketListingView';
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

beforeAll(() => {
	vi.useFakeTimers();
	vi.setSystemTime(NOW);
});
afterAll(() => vi.useRealTimers());

const detail = (over: Partial<MarketListingDetail> = {}): MarketListingDetail => ({
	listing_id: 9,
	seller_account: 'seller',
	item_ref: ref({ kind: 'mc_item', id: 'golden_apple', qty: 4 }),
	currency: 'khash',
	buy_now_price: 900,
	min_bid: 100,
	current_bid: null,
	current_bid_id: null,
	listing_status: 'active',
	expires_at: inH(2),
	created_at: inH(-3),
	updated_at: inH(-1),
	settled_at: null,
	bids: [],
	...over,
});

describe('readId', () => {
	it('reads a positive whole id and nothing else', () => {
		expect(readId('?id=42')).toBe(42);
		expect(readId('?id=0')).toBeNull();
		expect(readId('?id=4.2')).toBeNull();
		expect(readId('?id=')).toBeNull();
		expect(readId('')).toBeNull();
	});
});

describe('can', () => {
	it('lets a signed-in buyer buy and bid', () => {
		expect(can(detail(), true, 'me', NOW)).toMatchObject({ active: true, seller: false, buy: true, bid: true, cancel: false, signIn: false });
	});

	it('gives the seller only cancel', () => {
		expect(can(detail(), true, 'seller', NOW)).toMatchObject({ seller: true, buy: false, bid: false, cancel: true });
	});

	it('asks a visitor to sign in', () => {
		expect(can(detail(), false, null, NOW)).toMatchObject({ buy: false, bid: false, signIn: true });
	});

	it('offers nothing once closed, by status or by clock', () => {
		expect(can(detail({ listing_status: 'sold' }), true, 'me', NOW)).toMatchObject({ active: false, buy: false, bid: false, signIn: false });
		expect(can(detail({ expires_at: inH(-0.1) }), true, 'me', NOW).active).toBe(false);
	});

	it('hides what the listing does not take', () => {
		expect(can(detail({ buy_now_price: null }), true, 'me', NOW).buy).toBe(false);
		expect(can(detail({ min_bid: null }), true, 'me', NOW).bid).toBe(false);
	});
});

describe('nextBid and parseBid', () => {
	it('opens at the minimum and then steps one past the top bid', () => {
		expect(nextBid({ current_bid: null, min_bid: 100 })).toBe(100);
		expect(nextBid({ current_bid: 150, min_bid: 100 })).toBe(151);
	});

	it('takes a whole amount at or over the minimum', () => {
		const at = { current_bid: 150, min_bid: 100, buy_now_price: 900 };
		expect(parseBid(' 151 ', at)).toEqual({ ok: true, amount: 151 });
		expect(parseBid('150', at)).toEqual({ ok: false, error: 'Bid at least 151 KHash.' });
		for (const bad of ['abc', '', '2.5', '1e3', '0x10', '9007199254740993']) expect(parseBid(bad, at).ok, bad).toBe(false);
	});

	it('refuses a bid above the buy-now price', () => {
		const at = { current_bid: null, min_bid: 100, buy_now_price: 900 };
		expect(parseBid('901', at)).toEqual({ ok: false, error: 'Buy now costs 900 KHash, so a bid cannot be above it.' });
		expect(parseBid('900', at).ok).toBe(true);
	});
});

describe('placedText', () => {
	it('says what became of the bid itself', () => {
		const with_ = (status: string) => placedText(detail({ bids: [{ bid_id: 7, amount: 900, status, placed_at: inH(0) }] as never }), 7, 900);
		expect(with_('active')).toContain('You lead at 900 KHash');
		expect(with_('won')).toBe('Your bid of 900 KHash won this listing.');
		expect(with_('outbid')).toContain('has since been outbid');
		expect(with_('refunded')).toContain('the listing closed');
		expect(placedText(detail({ bids: [] }), 7, 900)).toContain('was placed');
	});
});

describe('heroHtml', () => {
	it('names the item, its stack, status, seller and watch star', () => {
		const html = heroHtml(detail(), true);
		expect(html).toContain('Golden apple');
		expect(html).toContain('4 in the stack');
		expect(html).toContain('>Live<');
		expect(html).toContain('<code>seller</code>');
		expect(html).toContain('kbve-market__watch--on');
	});
});

describe('closesText', () => {
	it('counts down while live and says how it ended after', () => {
		expect(closesText(detail(), NOW).big).toBe('2h 0m');
		expect(closesText(detail({ listing_status: 'sold', settled_at: inH(-1) }), NOW)).toEqual({ big: 'Sold', small: 'Settled 1h ago' });
		expect(closesText(detail({ expires_at: inH(-2) }), NOW).big).toBe('Expired');
	});
});

describe('bid history', () => {
	it('reads the bids newest first and draws each', () => {
		const rows = bidRows(
			detail({
				bids: [
					{ bid_id: 1, amount: 100, status: 'outbid', placed_at: inH(-2) },
					{ bid_id: 2, amount: 150, status: 'active', placed_at: inH(-1) },
				],
			}),
		);
		expect(rows.map((r) => r.amount)).toEqual([150, 100]);
		expect(bidHistoryHtml(rows[0])).toContain('150 KHash');
		expect(bidHistoryHtml(rows[0])).toContain('>Leading<');
		expect(bidHistoryHtml(rows[1])).toContain('>Outbid<');
	});
});
