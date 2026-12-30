// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));
vi.mock('@kbve/astro', () => ({ getAccessToken: async () => 't' }));

import { $auth } from '@kbve/droid/state/auth';
import * as api from './api';
import { HELD_ORDERS, bindStore, type StoreDeps } from './storeBind';
import type { StoreProduct } from './api';

const flush = () => new Promise((r) => setTimeout(r, 0));
const settle = async () => {
	for (let i = 0; i < 8; i++) await flush();
};

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-store data-sf-view="loading">
		<p data-sf-pack-error hidden></p>
		<p data-sf-pack-wait hidden></p>
		<div data-sf-packs></div>
		<p data-sf-pack-guest hidden></p>
		<p data-sf-error hidden><span data-sf-error-text></span><button data-sf-retry></button></p>
		<div data-sf-featured data-locked hidden><div data-sf-featured-product></div></div>
		<div data-sf-empty hidden></div>
		<p data-sf-solo hidden></p>
		<header data-sf-all-head hidden></header>
		<ul data-sf-products data-sk></ul>
		<section data-sf-checkout hidden><div data-sf-co-body></div></section>
		<section data-sf-orders-section hidden><ul data-sf-orders></ul></section>
	</div>`;
	return document.querySelector('[data-store]')!;
}

const IDIOT: StoreProduct = {
	product_id: 'p1',
	slug: 'i-am-an-idiot',
	title: 'Idiot',
	description: 'gag',
	price: 100,
	currency: 'credits',
	fulfillment: 'digital',
	asset_ref: {},
	variant_count: 0,
	created_at: '',
};
const MUG: StoreProduct = {
	...IDIOT,
	product_id: 'p2',
	slug: 'mug',
	title: 'Mug',
	description: 'cup',
	price: 500,
	fulfillment: 'physical',
	variant_count: 1,
};

class Err extends Error {
	constructor(
		public status: number,
		message = '',
		public code?: string,
	) {
		super(message);
	}
}

function fake(over: Partial<StoreDeps> = {}) {
	const calls: [string, ...unknown[]][] = [];
	let owned: string[] = [];
	const deps: StoreDeps = {
		catalog: async () => {
			calls.push(['catalog']);
			return [IDIOT, MUG];
		},
		myEntitlements: async () => {
			calls.push(['entitlements']);
			return owned.map((slug) => ({ item_id: 'i', slug, product_id: 'p', title: null, granted_at: '' }));
		},
		myOrders: async () => {
			calls.push(['orders']);
			return [];
		},
		buyProduct: async (slug, body) => {
			calls.push(['buy', slug, body]);
			owned = [...owned, slug];
			return { item_id: 'i1' };
		},
		productDetail: async (slug) => {
			calls.push(['detail', slug]);
			return {
				product: MUG,
				variants: [{ variant_id: 'v1', sku: 'MUG-W', attributes: {}, price: 500, stock: null }],
			};
		},
		buyPhysical: async (id, body) => {
			calls.push(['buyPhysical', id, body]);
			return { order_id: 42 };
		},
		topupCheckout: async (pack) => {
			calls.push(['topup', pack]);
			return { checkout_url: 'https://checkout.stripe.test/s' };
		},
		redirect: vi.fn(),
		walletRefresh: vi.fn(),
		key: () => 'k1',
		confirm: vi.fn(() => true),
		...over,
	};
	return { deps, calls };
}

const signIn = async (id = 'u1') => {
	$auth.set({ ...$auth.get(), tone: 'auth', id });
	await settle();
};
const click = (root: HTMLElement, sel: string) => root.querySelector<HTMLButtonElement>(sel)!.click();
const text = (root: HTMLElement, sel: string) => root.querySelector(sel)!.textContent ?? '';
const type = (root: HTMLElement, name: string, value: string) => {
	const el = root.querySelector<HTMLInputElement>(`[data-sf-co-form] [name="${name}"]`)!;
	el.value = value;
	el.dispatchEvent(new Event('input', { bubbles: true }));
};

describe('bindStore', () => {
	beforeEach(() => {
		sessionStorage.clear();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('shows the catalog to a guest with sign-in prompts', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStore(root, deps, async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await settle();
		expect(root.dataset['sfView']).toBe('ready');
		expect(text(root, '[data-sf-featured-product]')).toContain('Idiot');
		expect(text(root, '[data-sf-products]')).toContain('Mug');
		expect(text(root, '[data-sf-products]')).toContain('Sign in to buy · 500 credits');
		expect(root.querySelector<HTMLElement>('[data-sf-pack-guest]')!.hidden).toBe(false);
		expect(root.querySelectorAll('[data-sf-pack]:disabled')).toHaveLength(3);
		expect(calls.some(([c]) => c === 'entitlements')).toBe(false);
		off();
	});

	it('hides the All products heading when the featured drop is the only listing', async () => {
		const root = page();
		const { deps } = fake({ catalog: async () => [IDIOT] });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		expect(root.querySelector<HTMLElement>('[data-sf-all-head]')!.hidden).toBe(true);
		expect(root.querySelector<HTMLElement>('[data-sf-solo]')!.hidden).toBe(false);
		off();
	});

	it('shows the empty shelf', async () => {
		const root = page();
		const { deps } = fake({ catalog: async () => [] });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		expect(root.querySelector<HTMLElement>('[data-sf-empty]')!.hidden).toBe(false);
		expect(root.querySelector<HTMLElement>('[data-sf-featured]')!.hidden).toBe(true);
		off();
	});

	it('walks a digital purchase through its steps and unlocks the card', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStore(root, deps, async () => {});
		await signIn();
		expect(root.querySelector('[data-sf-featured]')!.hasAttribute('data-locked')).toBe(true);
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(calls.find(([c]) => c === 'buy')).toEqual([
			'buy',
			'i-am-an-idiot',
			{ idempotency_key: 'k1', expected_total: 100, expected_currency: 'credits' },
		]);
		expect(deps.walletRefresh).toHaveBeenCalled();
		const feat = text(root, '[data-sf-featured-product]');
		expect(feat).toContain('Purchase complete');
		expect(feat).toContain('Unlocked — it is yours');
		expect(feat).toContain('Owned');
		expect(root.querySelector('[data-sf-featured]')!.hasAttribute('data-locked')).toBe(false);
		off();
	});

	it('treats an already-owned 409 as a success', async () => {
		const root = page();
		let tried = false;
		const { deps } = fake({
			buyProduct: async () => {
				tried = true;
				throw new Err(409, 'already owned');
			},
			myEntitlements: async () => (tried ? [{ item_id: 'i', slug: IDIOT.slug, product_id: 'p', title: null, granted_at: '' }] : []),
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('Purchase complete');
		off();
	});

	it('surfaces a failed purchase in the progress panel', async () => {
		const root = page();
		const { deps } = fake({
			buyProduct: async () => {
				throw new Err(402, 'insufficient', 'P1010');
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('Not enough credits. Top up above and try again.');
		expect(root.querySelector('[data-sf-buy="i-am-an-idiot"]')!.hasAttribute('disabled')).toBe(false);
		off();
	});

	it('opens the Stripe checkout by navigating to it', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-pack="small"]');
		await settle();
		expect(calls.find(([c]) => c === 'topup')).toEqual(['topup', 'small']);
		expect(deps.redirect).toHaveBeenCalledWith('https://checkout.stripe.test/s');
		off();
	});

	it('says when top-up is not available', async () => {
		const root = page();
		const { deps } = fake({
			topupCheckout: async () => {
				throw new Err(503, 'stripe not configured');
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-pack="medium"]');
		await settle();
		const err = root.querySelector<HTMLElement>('[data-sf-pack-error]')!;
		expect(err.hidden).toBe(false);
		expect(err.textContent).toBe('Credit top-up is not available yet.');
		expect(deps.redirect).not.toHaveBeenCalled();
		expect(root.querySelectorAll('[data-sf-pack]:disabled')).toHaveLength(0);
		off();
	});

	it('checks a physical product out with a shipping address', async () => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="mug"]');
		await settle();
		expect(root.querySelector<HTMLElement>('[data-sf-checkout]')!.hidden).toBe(false);
		expect(calls.find(([c]) => c === 'detail')).toEqual(['detail', 'mug']);
		const submit = () => root.querySelector<HTMLButtonElement>('[data-sf-co-form] button[type="submit"]')!;
		expect(submit().disabled).toBe(true);
		type(root, 'name', '');
		expect(text(root, '[data-sf-err="name"]')).toBe('Full name is required');
		for (const [k, v] of [
			['name', 'Ada'],
			['line1', '1 Lane'],
			['city', 'London'],
			['postal_code', 'N1'],
			['country', 'GB'],
		])
			type(root, k, v);
		type(root, 'qty', '2');
		expect(text(root, '[data-sf-err="name"]')).toBe('');
		expect(text(root, '[data-sf-co-meter]')).toContain('Shipping details complete');
		expect(submit().disabled).toBe(false);
		root.querySelector('[data-sf-co-form]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await settle();
		expect(calls.find(([c]) => c === 'buyPhysical')).toEqual([
			'buyPhysical',
			'v1',
			{
				qty: 2,
				shipping_address: {
					name: 'Ada',
					line1: '1 Lane',
					line2: '',
					city: 'London',
					region: '',
					postal_code: 'N1',
					country: 'GB',
				},
				idempotency_key: 'k1',
				expected_total: 1000,
				expected_currency: 'credits',
			},
		]);
		expect(text(root, '[data-sf-co-body]')).toContain('Order #42 placed');
		expect(deps.walletRefresh).toHaveBeenCalled();
		expect(calls.filter(([c]) => c === 'orders').length).toBeGreaterThan(1);
		click(root, '[data-sf-co-close]');
		expect(root.querySelector<HTMLElement>('[data-sf-checkout]')!.hidden).toBe(true);
		off();
	});

	it('shows an out-of-stock order failure', async () => {
		const root = page();
		const { deps } = fake({
			buyPhysical: async () => {
				throw new Err(400, 'stock', 'P1020');
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="mug"]');
		await settle();
		for (const [k, v] of [
			['name', 'Ada'],
			['line1', '1 Lane'],
			['city', 'London'],
			['postal_code', 'N1'],
			['country', 'GB'],
		])
			type(root, k, v);
		root.querySelector('[data-sf-co-form]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await settle();
		expect(text(root, '[data-sf-co-body]')).toContain('Out of stock or duplicate. Try again.');
		expect(root.querySelector<HTMLInputElement>('[data-sf-co-form] [name="name"]')!.value).toBe('Ada');
		off();
	});

	it('lists the signed-in account orders', async () => {
		const root = page();
		const { deps } = fake({
			myOrders: async () => [
				{
					order_id: 9,
					product_id: 'p2',
					variant_id: 'v1',
					qty: 1,
					product_slug: 'mug',
					product_title: 'Mug',
					variant_sku: 'MUG-W',
					unit_price: 500,
					currency: 'credits',
					fulfillment: 'physical',
					credits_amount: 500,
					status: 'paid',
					tracking: { carrier: null, number: null, url: null },
					created_at: '2026-11-20T00:00:00Z',
					updated_at: '2026-11-20T00:00:00Z',
				},
			],
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		expect(root.querySelector<HTMLElement>('[data-sf-orders-section]')!.hidden).toBe(false);
		expect(text(root, '[data-sf-orders]')).toContain('#9 · Mug · 1× · 500 credits');
		off();
	});

	it('repeats a lost order under one key, and the next order is a new one', async () => {
		const root = page();
		let n = 0;
		const keys: string[] = [];
		const { deps } = fake({
			key: () => `k${++n}`,
			buyPhysical: async (_v, body) => {
				keys.push(body.idempotency_key);
				if (keys.length === 1) throw new TypeError('Failed to fetch');
				return { order_id: 42 };
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		const order = async () => {
			for (const [k, v] of Object.entries({ name: 'Ada', line1: '1 Lane', city: 'London', postal_code: 'N1', country: 'GB' })) type(root, k, v);
			root.querySelector('[data-sf-co-form]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
			await settle();
		};
		click(root, '[data-sf-buy="mug"]');
		await settle();
		await order();
		expect(text(root, '[data-sf-co-body]')).toContain('it is not known whether your order went through');
		await order();
		expect(text(root, '[data-sf-co-body]')).toContain('Order #42 placed');
		click(root, '[data-sf-buy="mug"]');
		await settle();
		await order();
		expect(keys).toEqual(['k1', 'k1', 'k2']);
		off();
	});

	it('repeats a lost digital purchase under one key', async () => {
		const root = page();
		let n = 0;
		const keys: string[] = [];
		const { deps } = fake({
			key: () => `k${++n}`,
			buyProduct: async (_s, body) => {
				keys.push(body.idempotency_key);
				if (keys.length === 1) throw new Err(503);
				return { item_id: 'i1' };
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('it is not known whether your purchase went through');
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(keys).toEqual(['k1', 'k1']);
		off();
	});

	const ADA = { name: 'Ada', line1: '1 Lane', city: 'London', postal_code: 'N1', country: 'GB' };
	const openMug = async (root: HTMLElement) => {
		click(root, '[data-sf-buy="mug"]');
		await settle();
	};
	const place = async (root: HTMLElement, over: Record<string, string> = {}) => {
		for (const [k, v] of Object.entries({ ...ADA, ...over })) type(root, k, v);
		root.querySelector('[data-sf-co-form]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await settle();
	};
	/** Counts keys, and loses each order until `answer` is set. */
	const lossy = (over: Partial<StoreDeps> = {}) => {
		let n = 0;
		const keys: string[] = [];
		const state = { answer: false };
		const f = fake({
			key: () => `k${++n}`,
			buyPhysical: async (_v, body) => {
				keys.push(body.idempotency_key);
				if (!state.answer) throw new api.StoreApiError('Failed to fetch', 0);
				return { order_id: 42 };
			},
			...over,
		});
		return { ...f, keys, state };
	};

	it.each([
		['a dropped connection', () => Promise.reject(new TypeError('Failed to fetch'))],
		['a timeout', () => Promise.reject(new DOMException('timed out', 'TimeoutError'))],
		['an unreadable answer', () => Promise.resolve(new Response('<html>', { status: 200 }))],
		['a 200 of another shape', () => Promise.resolve(new Response('{}', { status: 200 }))],
	])('through the live client, %s leaves the outcome unknown', async (_name, answer) => {
		const sent = vi.spyOn(globalThis, 'fetch').mockImplementation(answer);
		const root = page();
		const { deps, calls } = fake({ buyPhysical: api.buyPhysical, buyProduct: api.buyProduct });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('it is not known whether your purchase went through');
		await openMug(root);
		const read = calls.filter(([c]) => c === 'orders').length;
		await place(root);
		expect(sent).toHaveBeenCalledTimes(2);
		expect(text(root, '[data-sf-co-body]')).toContain('it may already be placed and paid for');
		expect(root.querySelector('[data-sf-co-body] a')!.getAttribute('href')).toBe('/dashboard/orders/');
		expect(calls.filter(([c]) => c === 'orders').length).toBeGreaterThan(read);
		off();
		sent.mockRestore();
	});

	it('through the live client, a refusal is still a refusal', async () => {
		const sent = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response('{"error":"insufficient_funds"}', { status: 402 }));
		const root = page();
		const { deps } = fake({ buyPhysical: api.buyPhysical });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root);
		expect(text(root, '[data-sf-co-body]')).toContain('Not enough credits.');
		expect(text(root, '[data-sf-co-body]')).not.toContain('may already be placed');
		await place(root, { qty: '2' });
		expect(deps.confirm).not.toHaveBeenCalled();
		off();
		sent.mockRestore();
	});

	it('warns before a changed order goes out after a lost one', async () => {
		const root = page();
		const confirm = vi.fn(() => false);
		const { deps, keys, state } = lossy({ confirm });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root);
		await place(root, { qty: '2' });
		expect(confirm).toHaveBeenCalledWith(expect.stringContaining('second order that you also pay for'));
		expect(keys).toEqual(['k1']);
		confirm.mockReturnValue(true);
		await place(root, { qty: '2' });
		expect(keys).toEqual(['k1', 'k2']);
		confirm.mockClear();
		state.answer = true;
		await place(root, { qty: '1' });
		expect(confirm).not.toHaveBeenCalled();
		expect(keys).toEqual(['k1', 'k2', 'k1']);
		off();
	});

	it('keeps the key of a lost order over a reload, and no address', async () => {
		let root = page();
		const a = lossy();
		let off = bindStore(root, a.deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root);
		off();
		const kept = sessionStorage.getItem(HELD_ORDERS)!;
		expect(kept).toContain('k1');
		for (const v of Object.values(ADA)) expect(kept).not.toContain(`"${v}`);

		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
		root = page();
		const b = lossy({ key: () => 'fresh' });
		b.state.answer = true;
		off = bindStore(root, b.deps, async () => {});
		await signIn();
		await openMug(root);
		expect(text(root, '[data-sf-co-body]')).toContain('it may already be placed and paid for');
		await place(root);
		expect(b.keys).toEqual(['k1']);
		expect(sessionStorage.getItem(HELD_ORDERS)).toBeNull();
		off();
	});

	it('drops the kept key when the page is loaded again for another account', async () => {
		sessionStorage.setItem(HELD_ORDERS, JSON.stringify({ account: 'u1', held: [['x', 'k1']] }));
		const root = page();
		const off = bindStore(root, fake().deps, async () => {});
		await signIn('u2');
		expect(sessionStorage.getItem(HELD_ORDERS)).toBeNull();
		await openMug(root);
		expect(text(root, '[data-sf-co-body]')).not.toContain('may already be placed');
		off();
	});

	it('leaves the next account no address, key, order or message of the last one', async () => {
		const root = page();
		let who = 'u1';
		const { deps, keys } = lossy({
			topupCheckout: async () => {
				throw new Err(503);
			},
			buyProduct: async () => {
				throw new Err(402);
			},
			myOrders: async () => {
				if (who === 'u2') throw new Err(500);
				return [{ order_id: 9, product_title: 'Mug', qty: 1, credits_amount: 500, currency: 'credits', status: 'paid', created_at: '' }] as never;
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-pack="small"]');
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		await openMug(root);
		await place(root);
		who = 'u2';
		await signIn('u2');
		expect(root.querySelector<HTMLElement>('[data-sf-checkout]')!.hidden).toBe(true);
		expect(root.innerHTML).not.toContain('Ada');
		expect(text(root, '[data-sf-featured-product]')).not.toContain('Not enough credits');
		expect(text(root, '[data-sf-pack-error]')).toBe('');
		expect(root.querySelector<HTMLElement>('[data-sf-orders-section]')!.hidden).toBe(true);
		await openMug(root);
		expect(root.querySelector<HTMLInputElement>('[data-sf-co-form] [name="name"]')!.value).toBe('');
		expect(text(root, '[data-sf-co-body]')).not.toContain('may already be placed');
		await place(root);
		expect(deps.confirm).not.toHaveBeenCalled();
		expect(keys).toHaveLength(2);
		expect(keys[1]).not.toBe(keys[0]);
		off();
	});

	it('repeats a lost order and a lost purchase under their own keys after a sign-out', async () => {
		const root = page();
		const bought: string[] = [];
		const { deps, keys, state } = lossy({
			buyProduct: async (_s, body) => {
				bought.push(body.idempotency_key);
				throw new Err(503);
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		await openMug(root);
		await place(root);
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await settle();
		expect(root.innerHTML).not.toContain('Ada');
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(bought[1]).toBe(bought[0]);
		await openMug(root);
		expect(text(root, '[data-sf-co-body]')).toContain('it may already be placed and paid for');
		state.answer = true;
		await place(root);
		expect(keys[1]).toBe(keys[0]);
		expect(keys).toHaveLength(2);
		off();
	});

	it('keeps an answer meant for the last account from the next one', async () => {
		const root = page();
		const late: (() => void)[] = [];
		const { deps } = fake({
			buyPhysical: () => new Promise((r) => late.push(() => r({ order_id: 42 }))),
			buyProduct: () => new Promise((r) => late.push(() => r({ item_id: 'i1' }))),
			topupCheckout: () => new Promise((r) => late.push(() => r({ checkout_url: 'https://checkout.stripe.test/s' }))),
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-pack="small"]');
		await openMug(root);
		await place(root);
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(late).toHaveLength(3);
		await signIn('u2');
		late.forEach((f) => f());
		await settle();
		expect(root.textContent).not.toContain('it is yours');
		expect(root.textContent).not.toContain('#42');
		expect(deps.redirect).not.toHaveBeenCalled();
		expect(root.querySelector('[data-sf-buy="i-am-an-idiot"]')!.hasAttribute('disabled')).toBe(false);
		off();
	});

	it('never calls an item owned on a refused key', async () => {
		const root = page();
		const { deps } = fake({
			buyProduct: async () => {
				throw new Err(409, 'idempotency_key reused with different payload', 'replay_mismatch');
			},
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).not.toContain('Purchase complete');
		expect(text(root, '[data-sf-featured-product]')).toContain('refused this purchase');
		expect(root.querySelector('[data-sf-featured]')!.hasAttribute('data-locked')).toBe(true);
		off();
	});

	const refusal = (unit_price: number, total: number, currency = 'credits') =>
		new Response(JSON.stringify({ error: 'price_changed', message: 'm', unit_price, total, currency }), { status: 422 });
	const submitOf = (root: HTMLElement) => root.querySelector('[data-sf-co-form] button[type="submit"]')!.textContent;
	/** What each order through the live client carried. */
	const wire = (...answers: Response[]) => {
		const spy = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => answers.shift()!);
		const bodies = () => spy.mock.calls.map(([, init]) => JSON.parse(String(init!.body)));
		return { bodies, done: () => spy.mockRestore() };
	};

	it('shows the new price of an order drawn before it changed, and orders again under a new key', async () => {
		const w = wire(refusal(700, 1400, 'khash'), new Response('{"order_id":42}'));
		const root = page();
		let n = 0;
		const { deps } = fake({ buyPhysical: api.buyPhysical, key: () => `k${++n}` });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		type(root, 'qty', '2');
		expect(submitOf(root)).toBe('Buy · 1,000 credits');
		await place(root);
		expect(w.bodies()).toHaveLength(1);
		expect(text(root, '[data-sf-co-body]')).toContain('It is 1,400 khash now');
		expect(text(root, '[data-sf-co-body]')).toContain('700 khash');
		expect(submitOf(root)).toBe('Buy · 1,400 khash');
		expect(root.querySelector<HTMLInputElement>('[data-sf-co-form] [name="name"]')!.value).toBe('Ada');
		expect(sessionStorage.getItem(HELD_ORDERS)).toBeNull();
		await place(root);
		expect(deps.confirm).not.toHaveBeenCalled();
		expect(w.bodies()).toMatchObject([
			{ idempotency_key: 'k1', expected_total: 1000, expected_currency: 'credits' },
			{ idempotency_key: 'k2', expected_total: 1400, expected_currency: 'khash' },
		]);
		expect(text(root, '[data-sf-co-body]')).toContain('Order #42 placed');
		expect(text(root, '[data-sf-co-body]')).toContain('Paid in khash');
		off();
		w.done();
	});

	it('shows the new price of a digital item, and buys again under a new key', async () => {
		const w = wire(refusal(900, 900), new Response('{"item_id":"i1"}'));
		const root = page();
		let n = 0;
		const { deps } = fake({ buyProduct: api.buyProduct, key: () => `k${++n}` });
		const off = bindStore(root, deps, async () => {});
		await signIn();
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('It is 900 credits now');
		expect(text(root, '[data-sf-buy="i-am-an-idiot"]')).toBe('Buy · 900 credits');
		expect(w.bodies()).toHaveLength(1);
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(w.bodies()).toEqual([
			{ idempotency_key: 'k1', expected_total: 100, expected_currency: 'credits' },
			{ idempotency_key: 'k2', expected_total: 900, expected_currency: 'credits' },
		]);
		off();
		w.done();
	});

	it('repeats a lost order under its key though the price changed since', async () => {
		let price = 500;
		const root = page();
		const { deps, keys, state } = lossy({
			productDetail: async () => ({
				product: MUG,
				variants: [{ variant_id: 'v1', sku: 'MUG-W', attributes: {}, price, stock: null }],
			}),
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root);
		price = 700;
		await openMug(root);
		expect(submitOf(root)).toBe('Buy · 700 credits');
		state.answer = true;
		await place(root);
		expect(keys).toEqual(['k1', 'k1']);
		expect(deps.confirm).not.toHaveBeenCalled();
		off();
	});

	it('shows the new price when there are not enough credits for it', async () => {
		let price = 500;
		const root = page();
		const short = async () => {
			price = 700;
			throw new Err(402);
		};
		const { deps } = fake({
			catalog: async () => [{ ...IDIOT, price }, MUG],
			productDetail: async () => ({
				product: MUG,
				variants: [{ variant_id: 'v1', sku: 'MUG-W', attributes: {}, price, stock: null }],
			}),
			buyPhysical: short,
			buyProduct: short,
		});
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root);
		expect(text(root, '[data-sf-co-body]')).toContain('it is 700 credits now, and you do not have enough');
		expect(submitOf(root)).toBe('Buy · 700 credits');
		price = 500;
		click(root, '[data-sf-buy="i-am-an-idiot"]');
		await settle();
		expect(text(root, '[data-sf-featured-product]')).toContain('it is 700 credits now, and you do not have enough');
		expect(text(root, '[data-sf-buy="i-am-an-idiot"]')).toBe('Buy · 700 credits');
		off();
	});

	it.each(['1,5', '1.5', '1e3', '2 5', '0', '', '1001'])('sends no order for a quantity of "%s"', async (qty) => {
		const root = page();
		const { deps, calls } = fake();
		const off = bindStore(root, deps, async () => {});
		await signIn();
		await openMug(root);
		await place(root, { qty });
		expect(calls.some(([c]) => c === 'buyPhysical')).toBe(false);
		expect(text(root, '[data-sf-qty-err]')).toContain('whole number from 1 to 1,000');
		off();
	});
});
