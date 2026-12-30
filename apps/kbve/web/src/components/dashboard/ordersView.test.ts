import { describe, expect, it } from 'vitest';
import type { Tracking } from '@kbve/proto/wallet-schema';
import {
	entries,
	entryHtml,
	summary,
	timelineHtml,
	trackingOf,
	type Order,
	type Purchase,
} from './ordersView';

const buy = (id: number, day: string, over: Partial<Purchase> = {}): Purchase => ({
	purchase_id: id,
	slug: `p${id}`,
	title: `Item ${id}`,
	price: 100,
	currency: 'credits',
	result_kind: 'minted',
	created_at: `2026-${day}T12:00:00Z`,
	...over,
});

const track = (over: Partial<Tracking> = {}): Tracking => ({ carrier: null, number: null, url: null, ...over });

const ship = (id: number, day: string, over: Partial<Order> = {}): Order => ({
	order_id: id,
	qty: 1,
	product_title: `Shirt ${id}`,
	variant_sku: 'TEE-M',
	currency: 'credits',
	fulfillment: 'physical',
	credits_amount: 500,
	status: 'paid',
	tracking: track(),
	created_at: `2026-${day}T12:00:00Z`,
	updated_at: `2026-${day}T12:00:00Z`,
	...over,
});

describe('ordersView', () => {
	it('merges both kinds newest first', () => {
		const list = entries([buy(1, '10-01')], [ship(2, '11-05'), ship(3, '09-01')]);
		expect(list.map((e) => e.kind)).toEqual(['shipped', 'digital', 'shipped']);
	});

	it('counts only credits that stayed spent', () => {
		const s = summary(
			[buy(1, '10-01'), buy(2, '10-02', { result_kind: 'already_owned' })],
			[ship(3, '10-03', { status: 'shipped' }), ship(4, '10-04', { status: 'refunded' })],
		);
		expect(s).toEqual({ spent: 600, receipts: 2, shipments: 2, moving: 1 });
	});

	it('reads tracking, and only https links', () => {
		expect(trackingOf(track({ carrier: 'UPS', number: '1Z9' }))).toEqual({ text: 'UPS 1Z9', url: '' });
		expect(trackingOf(track({ number: 'X1', url: 'https://t.example/X1' }))).toEqual({
			text: 'X1',
			url: 'https://t.example/X1',
		});
		expect(trackingOf(track({ url: 'javascript:alert(1)' }))).toBeNull();
		expect(trackingOf(track())).toBeNull();
	});

	it('marks the reached steps of a moving order and none of a refunded one', () => {
		const [moving] = entries([], [ship(1, '10-01', { status: 'shipped' })]);
		const html = entryHtml(moving!);
		expect(html.match(/data-done="true"/g)).toHaveLength(3);
		expect(html).toContain('aria-current="step"');
		const [back] = entries([], [ship(2, '10-01', { status: 'refunded' })]);
		expect(entryHtml(back!)).not.toContain('or-track');
		expect(entryHtml(back!)).toContain('data-void');
	});

	it('says no charge for a re-buy and escapes titles', () => {
		const [e] = entries([buy(1, '10-01', { result_kind: 'already_owned', title: '<b>x</b>' })], []);
		const html = entryHtml(e!);
		expect(html).toContain('No charge');
		expect(html).toContain('&lt;b&gt;x&lt;/b&gt;');
	});

	it('groups by month and filters by kind', () => {
		const list = entries([buy(1, '10-01')], [ship(2, '11-05')]);
		expect(timelineHtml(list, 'all').match(/or-month__title/g)).toHaveLength(2);
		expect(timelineHtml(list, 'digital')).not.toContain('Shirt');
		expect(timelineHtml([], 'all')).toBe('');
	});
});
