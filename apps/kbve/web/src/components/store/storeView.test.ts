import { describe, expect, it } from 'vitest';
import {
	DIGITAL_STEPS,
	buyErrorText,
	catalogNote,
	checkoutHtml,
	checkoutReady,
	fieldError,
	meterHtml,
	newCheckout,
	orderErrorText,
	orderRowHtml,
	packsHtml,
	productHtml,
	progressHtml,
	shelf,
	stillNeeded,
	topupErrorText,
	type MyStoreOrder,
	type StoreProduct,
} from './storeView';

const P = (over: Partial<StoreProduct> = {}): StoreProduct => ({
	product_id: 'p1',
	slug: 'coin',
	title: 'Coin',
	description: 'shiny',
	price: 50,
	currency: 'credits',
	fulfillment: 'digital',
	asset_ref: {},
	variant_count: 0,
	created_at: '',
	...over,
});

const ctx = { owned: false, authenticated: true, busy: false, progress: null };

describe('productHtml', () => {
	it('shows Owned and no buy button when owned', () => {
		const h = productHtml(P(), { ...ctx, owned: true });
		expect(h).toContain('Owned');
		expect(h).toContain('Unlocked. You own this.');
		expect(h).not.toContain('data-sf-buy');
	});

	it('asks a guest to sign in rather than offering the button', () => {
		const h = productHtml(P(), { ...ctx, authenticated: false });
		expect(h).toContain('Sign in to buy · 50 credits');
		expect(h).not.toContain('data-sf-buy');
	});

	it('marks a missing fulfillment as digital and physical or both as shipped', () => {
		const legacy = P();
		delete (legacy as Partial<StoreProduct>).fulfillment;
		expect(productHtml(legacy, ctx)).toContain('data-sf-kind="digital"');
		expect(productHtml(P({ fulfillment: 'physical' }), ctx)).toContain('data-sf-kind="physical"');
		expect(productHtml(P({ fulfillment: 'both' }), ctx)).toContain('data-sf-kind="physical"');
	});

	it('disables the button while buying and escapes the title', () => {
		const h = productHtml(P({ title: '<b>x</b>' }), { ...ctx, busy: true });
		expect(h).toContain('Purchasing…');
		expect(h).toContain(' disabled');
		expect(h).toContain('&lt;b&gt;');
	});
});

describe('shelf and catalogNote', () => {
	const idiot = P({ slug: 'i-am-an-idiot', title: 'Idiot' });
	it('pulls the featured drop out of the grid', () => {
		const s = shelf([idiot, P()]);
		expect(s.featured?.title).toBe('Idiot');
		expect(s.rest.map((p) => p.slug)).toEqual(['coin']);
	});
	it('names what the catalog holds', () => {
		expect(catalogNote(false, [])).toBe('loading');
		expect(catalogNote(true, [])).toBe('empty');
		expect(catalogNote(true, [idiot])).toBe('only');
		expect(catalogNote(true, [idiot, P()])).toBe('all');
	});
});

describe('progressHtml', () => {
	it('walks the steps and reports completion', () => {
		const running = progressHtml(DIGITAL_STEPS, { activeIndex: 1, status: 'running' });
		expect(running).toContain('Syncing wallet and inventory');
		expect(running).toContain('Step 2 of 3');
		expect(running).toContain('data-state="done"');
		const done = progressHtml(DIGITAL_STEPS, { activeIndex: 2, status: 'done' });
		expect(done).toContain('Purchase complete');
		expect(done).toContain('Step 3 of 3');
		expect(done).not.toContain('data-state="pending"');
	});
	it('marks the failed step', () => {
		const h = progressHtml(DIGITAL_STEPS, { activeIndex: 0, status: 'error', error: 'nope' });
		expect(h).toContain('nope');
		expect(h).toContain('data-state="failed"');
	});
});

describe('error text', () => {
	it('matches the purchase, top-up and order wording', () => {
		expect(buyErrorText(402, '')).toBe('Not enough credits. Top up above and try again.');
		expect(buyErrorText(401, '')).toBe('Sign in to buy.');
		expect(buyErrorText(500, 'boom')).toBe('boom');
		expect(topupErrorText(503, '')).toBe('Credit top-up is not available yet.');
		expect(topupErrorText(401, '')).toBe('Sign in to buy credits.');
		expect(orderErrorText(402, undefined, '')).toBe('Not enough credits.');
		expect(orderErrorText(400, 'P1020', '')).toBe('Out of stock or duplicate. Try again.');
		expect(orderErrorText(409, undefined, '')).toBe('Out of stock or duplicate. Try again.');
	});
});

describe('packsHtml', () => {
	it('renders one button per pack, disabled for a guest or while one is opening', () => {
		const h = packsHtml(true, null);
		expect(h).toContain('100 credits · $1');
		expect(h).toContain('550 credits · $5');
		expect(h).toContain('1200 credits · $10');
		expect(h).not.toContain('disabled');
		expect(packsHtml(false, null)).toContain('disabled');
		expect(packsHtml(true, 'small')).toContain('Redirecting…');
	});
});

describe('orderRowHtml', () => {
	it('lists the order like the RN history line', () => {
		const o = {
			order_id: 7,
			product_title: 'Mug',
			qty: 2,
			credits_amount: 1000,
			currency: 'credits',
			status: 'shipped',
			created_at: '2026-11-20T00:00:00Z',
		} as MyStoreOrder;
		const h = orderRowHtml(o);
		expect(h).toContain('#7 · Mug · 2× · 1,000 credits');
		expect(h).toContain('On the way');
	});
});

describe('checkout', () => {
	it('is not ready until a variant and every required field are set', () => {
		const c = newCheckout('mug', 'Mug');
		expect(checkoutReady(c)).toBe(false);
		c.variantId = 'v1';
		c.addr = { name: 'Ada', line1: '1 St', city: 'X', postal_code: '1', country: 'GB', region: '', line2: '' };
		expect(checkoutReady(c)).toBe(true);
		expect(meterHtml(c)).toContain('Shipping details complete');
	});

	it('names the missing fields and flags only touched ones', () => {
		const c = newCheckout('mug', 'Mug');
		expect(stillNeeded(c)).toBe('Still needed: Full name, Address line 1, City, Postal code, Country');
		expect(meterHtml(c)).toContain('0 of 5 required fields');
		expect(fieldError(c, 'name')).toBe('');
		c.touched.name = true;
		expect(fieldError(c, 'name')).toBe('Full name is required');
		c.touched.line2 = true;
		expect(fieldError(c, 'line2')).toBe('');
	});

	it('renders loading, no variants and the placed order', () => {
		const c = newCheckout('mug', 'Mug');
		expect(checkoutHtml(c)).toContain('Loading variants…');
		c.variants = [];
		expect(checkoutHtml(c)).toContain('nothing to check out');
		c.variants = [{ variant_id: 'v1', sku: 'MUG-W', attributes: {}, price: 500, stock: 3 }];
		c.variantId = 'v1';
		expect(checkoutHtml(c)).toContain('MUG-W · 500 credits · 3 left');
		c.done = 42;
		c.phase = { activeIndex: 2, status: 'done' };
		const h = checkoutHtml(c);
		expect(h).toContain('Order #42 placed');
		expect(h).toContain('Track it in your order history');
	});
});
