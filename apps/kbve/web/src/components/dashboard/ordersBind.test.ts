// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import type { StoreOrder, StorePurchase } from '@kbve/proto/wallet-schema';
import { ORDERS_CACHE, bindOrders, type OrdersDeps } from './ordersBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-orders data-or-view="loading">
		<dd data-or-stat="spent"></dd><dd data-or-stat="receipts"></dd><dd data-or-stat="shipments"></dd>
		<dd data-or-stat-note="shipments"></dd><dd data-or-stat="moving"></dd><dd data-or-stat-note="moving"></dd>
		<div data-or-latest></div>
		<button data-or-filter="all" aria-pressed="true"><span data-or-count="all"></span></button>
		<button data-or-filter="shipped" aria-pressed="false"><span data-or-count="shipped"></span></button>
		<p data-or-error hidden><span data-or-error-text></span><button data-or-retry></button></p>
		<ul data-or-list data-sk></ul>
		<div data-or-empty hidden><p data-or-empty-text></p></div>
		<template data-or-icon="digital"><svg id="i-d"></svg></template>
	</section>`;
	return document.querySelector('[data-orders]')!;
}

const PURCHASE: StorePurchase = {
	purchase_id: 7,
	product_id: 'p1',
	slug: 'badge',
	title: 'Founder badge',
	item_id: 'i1',
	price: 250,
	currency: 'credits',
	result_kind: 'minted',
	ledger_id: 3,
	created_at: '2026-11-02T00:00:00Z',
};
const ORDER: StoreOrder = {
	order_id: 9,
	product_id: 'p2',
	variant_id: 'v1',
	qty: 1,
	product_slug: 'hoodie',
	product_title: 'Hoodie',
	variant_sku: 'HD-L',
	unit_price: 900,
	currency: 'credits',
	fulfillment: 'physical',
	credits_amount: 900,
	status: 'shipped',
	tracking: { carrier: 'UPS', number: '1Z', url: null },
	created_at: '2026-11-03T00:00:00Z',
	updated_at: '2026-11-04T00:00:00Z',
};

function deps(over: Partial<OrdersDeps> = {}): OrdersDeps {
	return {
		token: async () => 't',
		get: (async (path: string) => (path.includes('purchases') ? [PURCHASE] : [ORDER])) as OrdersDeps['get'],
		...over,
	};
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	for (let i = 0; i < 4; i++) await flush();
};

describe('bindOrders', () => {
	beforeEach(() => {
		localStorage.clear();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('fills stats and the timeline, then caches the answer', async () => {
		const root = page();
		const off = bindOrders(root, deps(), async () => {});
		await signIn();
		expect(root.dataset['orView']).toBe('ready');
		expect(root.querySelector('[data-or-stat="spent"]')!.textContent).toBe('1,150');
		expect(root.querySelector('[data-or-stat="moving"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-or-latest]')!.textContent).toContain('Hoodie');
		const list = root.querySelector('[data-or-list]')!;
		expect(list.hasAttribute('data-sk')).toBe(false);
		expect(list.textContent).toContain('Hoodie');
		expect(list.textContent).toContain('UPS 1Z');
		expect(list.querySelector('#i-d')).not.toBeNull();
		expect(JSON.parse(localStorage.getItem(ORDERS_CACHE)!).user_id).toBe('u1');
		off();
	});

	it('filters to shipped goods', async () => {
		const root = page();
		const off = bindOrders(root, deps(), async () => {});
		await signIn();
		root.querySelector<HTMLButtonElement>('[data-or-filter="shipped"]')!.click();
		const list = root.querySelector('[data-or-list]')!;
		expect(list.textContent).not.toContain('Founder badge');
		expect(root.querySelector('[data-or-filter="shipped"]')!.getAttribute('aria-pressed')).toBe('true');
		off();
	});

	it('keeps the saved copy and says so when the service fails', async () => {
		localStorage.setItem(ORDERS_CACHE, JSON.stringify({ user_id: 'u1', purchases: [PURCHASE], orders: [] }));
		const root = page();
		const off = bindOrders(
			root,
			deps({ get: (async () => { throw new Error('HTTP 503'); }) as OrdersDeps['get'] }),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-or-list]')!.textContent).toContain('Founder badge');
		expect(root.querySelector<HTMLElement>('[data-or-error]')!.hidden).toBe(false);
		off();
	});

	it('shows the empty state with no purchases', async () => {
		const root = page();
		const off = bindOrders(root, deps({ get: (async () => []) as OrdersDeps['get'] }), async () => {});
		await signIn();
		expect(root.querySelector<HTMLElement>('[data-or-empty]')!.hidden).toBe(false);
		expect(root.querySelector('[data-or-empty-text]')!.textContent).toMatch(/^No purchases yet/);
		off();
	});

	it('gates a guest', async () => {
		const root = page();
		const off = bindOrders(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['orView']).toBe('unauthenticated');
		off();
	});
});
