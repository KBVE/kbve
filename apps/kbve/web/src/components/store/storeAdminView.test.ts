import { describe, expect, it } from 'vitest';
import type { ShippingAddress } from '@kbve/proto/wallet-schema';
import {
	errorText,
	nextUp,
	nextUpHtml,
	orderRowHtml,
	productRowHtml,
	queue,
	shipTo,
	summary,
	type RowCtx,
	type StaffOrder,
	type StoreProduct,
} from './storeAdminView';

const NOW = Date.parse('2026-11-22T12:00:00Z');
const daysAgo = (d: number) => new Date(NOW - d * 86_400_000).toISOString();

const addr = (over: Partial<ShippingAddress>): ShippingAddress => ({
	name: '',
	line1: '',
	line2: null,
	city: '',
	region: '',
	postal_code: '',
	country: '',
	...over,
});

const order = (over: Partial<StaffOrder> = {}): StaffOrder => ({
	order_id: 1,
	account_id: 'a',
	product_id: 'p1',
	variant_id: 'v1',
	qty: 1,
	credits_amount: 900,
	status: 'paid',
	shipping_address: addr({ name: 'Ada', line1: '1 Road', city: 'Leeds', postal_code: 'LS1', country: 'GB' }),
	tracking: { carrier: null, number: null, url: null },
	created_at: daysAgo(2),
	updated_at: daysAgo(2),
	...over,
});

const product = (over: Partial<StoreProduct> = {}): StoreProduct => ({
	product_id: 'p1',
	slug: 'hoodie',
	title: 'Hoodie',
	description: null,
	price: 900,
	currency: 'credits',
	fulfillment: 'physical',
	asset_ref: {},
	variant_count: 2,
	created_at: daysAgo(30),
	...over,
});

const ctx = (over: Partial<RowCtx> = {}): RowCtx => ({ armed: null, busy: null, shipping: null, ...over });
const titles = new Map([['p1', 'Hoodie']]);

describe('queue', () => {
	const rows = [
		order({ order_id: 1, created_at: daysAgo(1) }),
		order({ order_id: 2, status: 'processing', created_at: daysAgo(3) }),
		order({ order_id: 3, status: 'shipped', updated_at: daysAgo(1) }),
		order({ order_id: 4, status: 'refunded', created_at: daysAgo(0) }),
	];
	it('puts the oldest waiting order first', () => {
		expect(queue(rows, 'todo').map((o) => o.order_id)).toEqual([2, 1]);
	});
	it('lists shipped and all', () => {
		expect(queue(rows, 'shipped').map((o) => o.order_id)).toEqual([3]);
		expect(queue(rows, 'all').map((o) => o.order_id)).toEqual([4, 1, 3, 2]);
	});
});

describe('summary', () => {
	it('counts waiting, this week and refunds', () => {
		const s = summary(
			[
				order(),
				order({ order_id: 2, status: 'shipped', updated_at: daysAgo(2) }),
				order({ order_id: 3, status: 'delivered', updated_at: daysAgo(1) }),
				order({ order_id: 4, status: 'delivered', updated_at: daysAgo(9) }),
				order({ order_id: 5, status: 'refunded' }),
			],
			[product(), product({ product_id: 'p2', fulfillment: 'digital' })],
			NOW,
		);
		expect(s).toMatchObject({ live: 2, physical: 1, todo: 1, shippedWeek: 2, deliveredWeek: 1, refunds: 1 });
		expect(s.oldest).toBe(daysAgo(2));
	});
});

describe('order rows', () => {
	it('offers the printer, the next step and refund on a paid order', () => {
		const html = orderRowHtml(order(), titles, ctx());
		expect(html).toContain('Hoodie');
		expect(html).toContain('Ship to Ada, 1 Road, Leeds LS1, GB');
		expect(html).toContain('data-sa-act="pod"');
		expect(html).toContain('data-sa-to="processing"');
		expect(html).toContain('>Refund<');
	});

	it('asks for a second click before refunding', () => {
		const html = orderRowHtml(order(), titles, ctx({ armed: 'refund:1' }));
		expect(html).toContain('Confirm refund');
		expect(html).toContain('data-armed');
	});

	it('opens the ship form in place of the ship button', () => {
		const p = order({ status: 'processing' });
		expect(orderRowHtml(p, titles, ctx())).toContain('data-sa-act="ship"');
		const open = orderRowHtml(p, titles, ctx({ shipping: 1 }));
		expect(open).toContain('data-sa-ship="1"');
		expect(open).not.toContain('data-sa-act="ship"');
	});

	it('offers nothing on a refunded order and names an unknown product by id', () => {
		const html = orderRowHtml(order({ status: 'refunded', product_id: 'abcdef1234' }), titles, ctx());
		expect(html).not.toContain('data-sa-act');
		expect(html).toContain('Product abcdef12');
	});
});

describe('product rows', () => {
	it('hides or retires a live product, and brings a parked one back', () => {
		const live = productRowHtml(product(), 'active', ctx(), { open: false, parked: [] });
		expect(live).toContain('data-sa-act="hide-product"');
		expect(live).toContain('data-sa-act="retire-product"');
		expect(live).toContain('Variants (2)');
		const parked = productRowHtml(product(), 'retired', ctx(), { open: false, parked: [] });
		expect(parked).toContain('data-sa-act="live-product"');
		expect(parked).toContain('Retired');
	});

	it('lists variants when open', () => {
		const html = productRowHtml(product(), 'active', ctx(), {
			open: true,
			state: [{ variant_id: 'v1', sku: 'HD-L', attributes: { size: 'L' }, price: 900, stock: null }],
			parked: [],
		});
		expect(html).toContain('HD-L');
		expect(html).toContain('size L, 900 credits, unlimited stock');
		expect(html).toContain('data-sa-act="retire-variant"');
	});
});

describe('helpers', () => {
	it('reads an address without empty parts', () => {
		expect(shipTo(addr({ name: 'Ada', country: 'GB' }))).toBe('Ada, GB');
		expect(shipTo(null)).toBe('');
	});

	it('words errors by status', () => {
		expect(errorText(403, '')).toBe('This account is not staff.');
		expect(errorText(409, 'bad transition')).toBe('bad transition');
		expect(errorText(500, '')).toBe('The store answered 500.');
	});

	it('names the next order or says the queue is clear', () => {
		expect(nextUp([], titles)).toBeNull();
		expect(nextUpHtml(null)).toContain('The queue is clear');
		expect(nextUp([order()], titles)?.title).toBe('Hoodie');
	});
});
