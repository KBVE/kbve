// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import type {
	OrderStatusValue,
	StoreAdvanceOrderRequest,
	StoreProduct,
	StoreStaffOrder,
} from '@kbve/proto/wallet-schema';
import { HttpError, STORE_ADMIN_CACHE, bindStoreAdmin, type StoreAdminDeps } from './storeAdminBind';
import { EDIT_EVENT, SAVED_EVENT, type EditTarget, type Saved } from './storeAdminForm';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-store-admin data-sa-view="loading">
		<span data-sa-stat="live"></span><span data-sa-stat-note="live"></span>
		<span data-sa-stat="todo"></span><span data-sa-stat-note="todo"></span>
		<span data-sa-stat="shipped"></span><span data-sa-stat-note="shipped"></span>
		<span data-sa-stat="refunds"></span><span data-sa-stat-note="refunds"></span>
		<div data-sa-next></div>
		<button data-sa-filter="todo" aria-pressed="true"><span data-sa-count="todo"></span></button>
		<button data-sa-filter="all" aria-pressed="false"><span data-sa-count="all"></span></button>
		<p data-sa-error="queue" hidden><span data-sa-error-text></span><button data-sa-retry></button></p>
		<ul data-sa-orders data-sk></ul>
		<div data-sa-orders-empty hidden><p data-sa-empty-text></p></div>
		<p data-sa-error="products" hidden><span data-sa-error-text></span></p>
		<ul data-sa-products data-sk></ul>
		<div data-sa-products-empty hidden></div>
	</div>`;
	return document.querySelector('[data-store-admin]')!;
}

const ORDER = (status: OrderStatusValue = 'paid'): StoreStaffOrder => ({
	order_id: 5,
	account_id: 'a',
	product_id: 'p1',
	variant_id: 'v1',
	qty: 1,
	credits_amount: 900,
	status,
	shipping_address: {
		name: 'Ada',
		line1: '',
		line2: null,
		city: '',
		region: '',
		postal_code: '',
		country: 'GB',
	},
	tracking: { carrier: null, number: null, url: null },
	created_at: '2026-11-20T00:00:00Z',
	updated_at: '2026-11-20T00:00:00Z',
});
const PRODUCT: StoreProduct = {
	product_id: 'p1',
	slug: 'hoodie',
	title: 'Hoodie',
	description: null,
	price: 900,
	currency: 'credits',
	fulfillment: 'physical',
	asset_ref: {},
	variant_count: 0,
	created_at: '2026-10-01T00:00:00Z',
};

type Call = [string, string, unknown];

function fake(over: (method: string, path: string, body: unknown) => unknown = () => undefined) {
	const calls: Call[] = [];
	let status: OrderStatusValue = 'paid';
	const deps: StoreAdminDeps = {
		token: async () => 't',
		call: (async (method: string, path: string, _t: string, body?: unknown) => {
			calls.push([method, path, body]);
			const o = over(method, path, body);
			if (o !== undefined) return o;
			if (path.startsWith('/api/v1/store/staff/orders?')) return [ORDER(status)];
			if (path === '/api/v1/store/products') return [PRODUCT];
			if (path.endsWith('/advance')) status = (body as StoreAdvanceOrderRequest).to_status;
			if (path.endsWith('/refund')) status = 'refunded';
			return undefined;
		}) as StoreAdminDeps['call'],
	};
	return { deps, calls };
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	for (let i = 0; i < 6; i++) await flush();
};
const settle = async () => {
	for (let i = 0; i < 6; i++) await flush();
};
const click = (root: HTMLElement, sel: string) => root.querySelector<HTMLButtonElement>(sel)!.click();

describe('bindStoreAdmin', () => {
	beforeEach(() => {
		localStorage.clear();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('fills the hero and the queue, then caches the answer', async () => {
		const root = page();
		const { deps } = fake();
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		expect(root.dataset['saView']).toBe('ready');
		expect(root.querySelector('[data-sa-stat="todo"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-sa-stat="live"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-sa-next]')!.textContent).toContain('Hoodie');
		expect(root.querySelector('[data-sa-orders]')!.textContent).toContain('Order 5');
		expect(root.querySelector('[data-sa-products]')!.textContent).toContain('Hoodie');
		expect(JSON.parse(localStorage.getItem(STORE_ADMIN_CACHE)!).user_id).toBe('u1');
		off();
	});

	it('refuses a non-staff account', async () => {
		const root = page();
		const { deps } = fake((_m, path) => {
			if (path.includes('/staff/')) throw new HttpError(403, 'staff permissions required');
		});
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		expect(root.dataset['saView']).toBe('forbidden');
		off();
	});

	it('refunds only on the second click', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		click(root, '[data-sa-act="refund"]');
		await settle();
		expect(calls.some(([, p]) => p.endsWith('/refund'))).toBe(false);
		expect(root.querySelector('[data-sa-act="refund"]')!.textContent).toBe('Confirm refund');
		click(root, '[data-sa-act="refund"]');
		await settle();
		expect(calls.find(([, p]) => p.endsWith('/refund'))).toEqual([
			'POST',
			'/api/v1/store/staff/orders/5/refund',
			{ reason: 'staff refund' },
		]);
		expect(root.querySelector('[data-sa-stat="refunds"]')!.textContent).toBe('1');
		off();
	});

	it('stands an armed refund down when something else is clicked', async () => {
		const root = page();
		const { deps } = fake();
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		click(root, '[data-sa-act="refund"]');
		click(root, '[data-sa-filter="all"]');
		expect(root.querySelector('[data-sa-act="refund"]')!.textContent).toBe('Refund');
		off();
	});

	it('advances an order and ships it with tracking', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		click(root, '[data-sa-act="advance"]');
		await settle();
		expect(calls.find(([, p]) => p.endsWith('/advance'))?.[2]).toEqual({ to_status: 'processing' });
		click(root, '[data-sa-act="ship"]');
		const form = root.querySelector<HTMLFormElement>('[data-sa-ship="5"]')!;
		form.querySelector<HTMLInputElement>('[name="carrier"]')!.value = 'UPS';
		form.querySelector<HTMLInputElement>('[name="number"]')!.value = '1Z9';
		form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await settle();
		expect(calls.filter(([, p]) => p.endsWith('/advance')).pop()?.[2]).toEqual({
			to_status: 'shipped',
			tracking: { carrier: 'UPS', number: '1Z9', url: null },
		});
		expect(root.querySelector('[data-sa-ship]')).toBeNull();
		off();
	});

	it('keeps a retired product on the list so it can be made live again', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		click(root, '[data-sa-act="retire-product"]');
		click(root, '[data-sa-act="retire-product"]');
		await settle();
		expect(calls.find(([, p]) => p.endsWith('/status'))).toEqual([
			'POST',
			'/api/v1/store/staff/products/p1/status',
			{ status: 'retired' },
		]);
		expect(root.querySelector('[data-sa-products]')!.textContent).toContain('Retired');
		expect(root.querySelector('[data-sa-stat="live"]')!.textContent).toBe('0');
		click(root, '[data-sa-act="live-product"]');
		await settle();
		expect(calls.filter(([, p]) => p.endsWith('/status')).pop()?.[2]).toEqual({ status: 'active' });
		expect(root.querySelector('[data-sa-stat="live"]')!.textContent).toBe('1');
		off();
	});

	it('shows a failed action on the board and keeps the page', async () => {
		const root = page();
		const { deps } = fake((_m, path) => {
			if (path.endsWith('/submit-pod')) throw new HttpError(503, 'pod not configured');
		});
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		click(root, '[data-sa-act="pod"]');
		await settle();
		const err = root.querySelector<HTMLElement>('[data-sa-error="queue"]')!;
		expect(err.hidden).toBe(false);
		expect(err.textContent).toContain('not configured');
		expect(root.dataset['saView']).toBe('ready');
		off();
	});

	it('opens the editor on a row with the product and its status', async () => {
		const root = page();
		const off = bindStoreAdmin(root, fake().deps, async () => {});
		await signIn();
		const seen: EditTarget[] = [];
		const on = (e: Event) => seen.push((e as CustomEvent<EditTarget>).detail);
		document.addEventListener(EDIT_EVENT, on);
		click(root, '[data-sa-act="edit-product"]');
		click(root, '[data-sa-act="add-variant"]');
		root.insertAdjacentHTML('beforeend', '<button data-sa-act="new-product" data-sa-id="new"></button>');
		click(root, '[data-sa-act="new-product"]');
		document.removeEventListener(EDIT_EVENT, on);
		expect(seen).toEqual([
			{ kind: 'product', product: PRODUCT, status: 'active' },
			{ kind: 'variant', product: PRODUCT, variant: null, status: 'active', taken: [] },
			{ kind: 'product', product: null, status: 'active', taken: ['hoodie'] },
		]);
		off();
	});

	it('parks a product saved as hidden and reloads', async () => {
		const root = page();
		const { deps, calls } = fake((_m, path) => (path === '/api/v1/store/products' ? [] : undefined));
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		const before = calls.length;
		const detail: Saved = {
			kind: 'product',
			id: 'p9',
			body: { slug: 'mug', title: 'Mug', description: null, price: 50, fulfillment: 'physical', asset_ref: {}, status: 'hidden' },
		};
		root.dispatchEvent(new CustomEvent(SAVED_EVENT, { detail }));
		await settle();
		expect(calls.slice(before).some(([, p]) => p === '/api/v1/store/products')).toBe(true);
		const list = root.querySelector('[data-sa-products]')!.textContent!;
		expect(list).toContain('Mug');
		expect(list).toContain('Hidden');
		off();
	});

	it('reopens a product’s variants after one is saved', async () => {
		const root = page();
		const { deps, calls } = fake((_m, path) =>
			path === '/api/v1/store/products/hoodie'
				? { product: PRODUCT, variants: [{ variant_id: 'v1', sku: 'HOOD-L', attributes: { size: 'L' }, price: 900, stock: 3 }] }
				: undefined,
		);
		const off = bindStoreAdmin(root, deps, async () => {});
		await signIn();
		const detail: Saved = {
			kind: 'variant',
			id: 'v1',
			product_id: 'p1',
			body: { sku: 'HOOD-L', attributes: { size: 'L' }, price: 900, stock: 3, status: 'active' },
		};
		root.dispatchEvent(new CustomEvent(SAVED_EVENT, { detail }));
		await settle();
		expect(calls.some(([, p]) => p === '/api/v1/store/products/hoodie')).toBe(true);
		expect(root.querySelector('[data-sa-products]')!.textContent).toContain('HOOD-L');
		off();
	});

	it('gates a guest', async () => {
		const root = page();
		const off = bindStoreAdmin(root, fake().deps, async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['saView']).toBe('unauthenticated');
		off();
	});
});
