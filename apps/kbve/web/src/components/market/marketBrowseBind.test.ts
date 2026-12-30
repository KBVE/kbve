// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import type { Item } from '../dashboard/inventoryView';
import { RequestError } from '../dashboard/sessionFetch';
import { PAGE_SIZE, bindMarketBrowse, type BrowseDeps } from './marketBrowseBind';
import type { MarketListing } from './marketBrowseView';
import type { WatchEntry } from './watchlist';
import type { ItemRef } from '@kbve/proto/wallet-schema';

const ref = (over: Partial<ItemRef> = {}): ItemRef => ({
	kind: 'mc_item',
	id: 'stone',
	qty: null,
	instance_id: null,
	nbt: null,
	...over,
});

const flush = async () => {
	for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
};
const NOW = Date.parse('2026-11-22T12:00:00Z');
const UUID = '0b6f3c1e-2a4d-4e5f-9a8b-7c6d5e4f3a2b';

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-market>
		<span data-mkt-stat="live"></span><span data-mkt-stat-note="live"></span>
		<span data-mkt-stat="buy"></span><span data-mkt-stat="auction"></span><span data-mkt-stat="closing"></span>
		<p data-mkt-shown></p>
		<button data-mkt-kind="all" aria-pressed="true"><span data-mkt-count="all"></span></button>
		<button data-mkt-kind="mc_item" aria-pressed="false"><span data-mkt-count="mc_item"></span></button>
		<button data-mkt-kind="rareicon_item" aria-pressed="false"><span data-mkt-count="rareicon_item"></span></button>
		<button data-mkt-kind="generic" aria-pressed="false"><span data-mkt-count="generic"></span></button>
		<button data-mkt-refresh></button>
		<p data-mkt-error hidden><span data-mkt-error-text></span><button data-mkt-retry></button></p>
		<ul data-mkt-list data-sk></ul>
		<div data-mkt-empty hidden><p data-mkt-empty-text></p></div>
		<div data-mkt-more-cell hidden><button data-mkt-more></button></div>
		<div data-mkt-sell="loading"></div>
		<div data-mkt-sell="unauthenticated" hidden></div>
		<form data-mkt-form data-mkt-sell="ready" hidden>
			<select name="item" data-mkt-item></select>
			<input name="item_id" data-mkt-item-id hidden />
			<span data-mkt-item-note></span>
			<input name="qty" /><span data-mkt-qty-note></span>
			<select name="duration"><option value="24h">24 hours</option></select>
			<input name="buy" /><input name="min" />
			<button type="submit">List it</button>
			<p data-mkt-sell-msg hidden></p>
		</form>
	</div>`;
	return document.querySelector('[data-market]')!;
}

const row = (id: number, over: Partial<MarketListing> = {}): MarketListing => ({
	listing_id: id,
	seller_account: 'acct',
	item_ref: ref({ kind: 'mc_item', id: 'stone' }),
	currency: 'khash',
	buy_now_price: 10,
	min_bid: null,
	current_bid: null,
	expires_at: new Date(NOW + 86_400_000).toISOString(),
	created_at: new Date(NOW - id * 1000).toISOString(),
	...over,
});

const ITEM: Item = { item_id: UUID, kind: 'mc_item', ref: 'diamond', qty: 2, nbt: null, state: 'held', created_at: '2026-11-01T00:00:00Z' };

function watchlist() {
	const on = new Set<string>();
	const subs = new Set<() => void>();
	return {
		has: (e: WatchEntry) => on.has(e.ref),
		toggle: (e: WatchEntry) => {
			if (!on.delete(e.ref)) on.add(e.ref);
			subs.forEach((f) => f());
		},
		subscribe: (fn: () => void) => {
			subs.add(fn);
			return () => void subs.delete(fn);
		},
	};
}

function deps(over: Partial<BrowseDeps['client']> = {}, search = ''): BrowseDeps & { client: BrowseDeps['client'] } {
	return {
		client: {
			token: async () => 't',
			listActive: vi.fn(async () => [row(1), row(2, { item_ref: ref({ kind: 'rareicon_item', id: 'gem' }) })]),
			myItems: vi.fn(async () => [ITEM]),
			createListing: vi.fn(async () => ({ id: 77 })),
			...over,
		},
		watchlist: watchlist(),
		now: () => NOW,
		search: () => search,
	};
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	await flush();
};

const q = <T extends Element = HTMLElement>(root: HTMLElement, sel: string) => root.querySelector<T>(sel)!;

describe('bindMarketBrowse', () => {
	beforeEach(() => {
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('loads listings for a visitor and keeps the sell form gated', async () => {
		const root = page();
		const off = bindMarketBrowse(root, deps(), async () => {});
		await flush();
		expect(q(root, '[data-mkt-list]').querySelectorAll('li')).toHaveLength(2);
		expect(q(root, '[data-mkt-stat="live"]').textContent).toBe('2');
		expect(q(root, '[data-mkt-count="rareicon_item"]').textContent).toBe('1');
		expect(q(root, '[data-mkt-shown]').textContent).toBe('2 of 2 shown');
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(q(root, '[data-mkt-sell="unauthenticated"]').hidden).toBe(false);
		expect(q(root, '[data-mkt-form]').hidden).toBe(true);
		off();
	});

	it('filters by kind and says when nothing matches', async () => {
		const root = page();
		const off = bindMarketBrowse(root, deps(), async () => {});
		await flush();
		q<HTMLButtonElement>(root, '[data-mkt-kind="rareicon_item"]').click();
		expect(q(root, '[data-mkt-list]').querySelectorAll('li')).toHaveLength(1);
		expect(q(root, '[data-mkt-kind="rareicon_item"]').getAttribute('aria-pressed')).toBe('true');
		q<HTMLButtonElement>(root, '[data-mkt-kind="generic"]').click();
		expect(q(root, '[data-mkt-empty]').hidden).toBe(false);
		expect(q(root, '[data-mkt-empty-text]').textContent).toBe('No active listings match this filter.');
		off();
	});

	it('pages on from the last row when a page comes back full', async () => {
		const full = Array.from({ length: PAGE_SIZE }, (_, i) => row(i + 1));
		const listActive = vi.fn(async (_n: number, after?: MarketListing) => (after ? [row(99)] : full));
		const root = page();
		const off = bindMarketBrowse(root, deps({ listActive }), async () => {});
		await flush();
		expect(q(root, '[data-mkt-more-cell]').hidden).toBe(false);
		q<HTMLButtonElement>(root, '[data-mkt-more]').click();
		await flush();
		expect(listActive).toHaveBeenLastCalledWith(PAGE_SIZE, full[PAGE_SIZE - 1]);
		expect(q(root, '[data-mkt-list]').querySelectorAll('li')).toHaveLength(PAGE_SIZE + 1);
		expect(q(root, '[data-mkt-more-cell]').hidden).toBe(true);
		off();
	});

	it('shows the error and retries', async () => {
		const listActive = vi.fn().mockRejectedValueOnce(new Error('HTTP 502')).mockResolvedValue([row(1)]);
		const root = page();
		const off = bindMarketBrowse(root, deps({ listActive }), async () => {});
		await flush();
		expect(q(root, '[data-mkt-error]').hidden).toBe(false);
		expect(q(root, '[data-mkt-error-text]').textContent).toBe('Listings could not load (HTTP 502).');
		q<HTMLButtonElement>(root, '[data-mkt-retry]').click();
		await flush();
		expect(q(root, '[data-mkt-error]').hidden).toBe(true);
		expect(q(root, '[data-mkt-list]').querySelectorAll('li')).toHaveLength(1);
		off();
	});

	it('toggles the watch star on a card', async () => {
		const root = page();
		const off = bindMarketBrowse(root, deps(), async () => {});
		await flush();
		q<HTMLButtonElement>(root, '[data-mkt-watch][data-mkt-ref="stone"]').click();
		expect(q(root, '[data-mkt-watch][data-mkt-ref="stone"]').getAttribute('aria-pressed')).toBe('true');
		off();
	});

	it('lists a held item and links the new listing', async () => {
		const d = deps({}, `?item=${UUID}`);
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		const form = q<HTMLFormElement>(root, '[data-mkt-form]');
		expect(form.hidden).toBe(false);
		expect(q<HTMLSelectElement>(root, '[data-mkt-item]').value).toBe(UUID);
		expect(q(root, '[data-mkt-qty-note]').textContent).toBe('Up to 2. Blank lists the whole stack.');
		q<HTMLInputElement>(root, '[name="min"]').value = '40';
		form.dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
		expect(d.client.createListing).toHaveBeenCalledWith('t', {
			src_item_id: UUID,
			qty: 2,
			buy_now_price: null,
			min_bid: 40,
			expires_at: new Date(NOW + 86_400_000).toISOString(),
		}, expect.any(String));
		const msg = q(root, '[data-mkt-sell-msg]');
		expect(msg.hidden).toBe(false);
		expect(msg.querySelector('a')!.getAttribute('href')).toBe('/market/listing/?id=77');
		off();
	});

	it('says what is wrong with the form without sending it', async () => {
		const d = deps();
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		q<HTMLFormElement>(root, '[data-mkt-form]').dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
		expect(d.client.createListing).not.toHaveBeenCalled();
		expect(q(root, '[data-mkt-sell-msg]').textContent).toBe('Pick an item from your inventory.');
		off();
	});

	it('falls back to pasting the id when the inventory will not load', async () => {
		const d = deps({ myItems: vi.fn(async () => Promise.reject(new Error('HTTP 500'))) });
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		expect(q(root, '[data-mkt-item]').hidden).toBe(true);
		expect(q(root, '[data-mkt-item-id]').hidden).toBe(false);
		q<HTMLInputElement>(root, '[data-mkt-item-id]').value = UUID;
		q<HTMLInputElement>(root, '[name="buy"]').value = '9';
		q<HTMLFormElement>(root, '[data-mkt-form]').dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
		expect(d.client.createListing).toHaveBeenCalledWith('t', expect.objectContaining({ src_item_id: UUID, qty: null, buy_now_price: 9 }), expect.any(String));
		off();
	});

	const sell = async (root: HTMLElement, v: Record<string, string>) => {
		for (const [k, x] of Object.entries(v)) q<HTMLInputElement>(root, `[name="${k}"]`).value = x;
		q(root, '[data-mkt-form]').dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
	};
	const says = (root: HTMLElement) => q(root, '[data-mkt-sell-msg]').textContent;

	it('repeats a lost listing as the same request, closing time included', async () => {
		const createListing = vi.fn().mockRejectedValueOnce(new TypeError('Failed to fetch')).mockResolvedValue({ id: 77 });
		const d = deps({ createListing }, `?item=${UUID}`);
		let now = NOW;
		d.now = () => now;
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		await sell(root, { qty: '1', buy: '9' });
		expect(says(root)).toContain('it is not known whether your listing went through');
		expect(q(root, '[data-mkt-sell-msg] a').getAttribute('href')).toBe('/dashboard/market/');
		now += 5_000;
		await sell(root, { qty: '1', buy: '8' });
		expect(createListing.mock.calls[1]![2]).not.toBe(createListing.mock.calls[0]![2]);
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		expect(createListing.mock.calls[2]).toEqual(createListing.mock.calls[0]);
		expect(says(root)).toContain('Listing 77 is live');
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		expect(createListing.mock.calls[3]![2]).not.toBe(createListing.mock.calls[0]![2]);
		off();
	});

	it('stays busy after a listing until the inventory is read again', async () => {
		const d = deps({}, `?item=${UUID}`);
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		let answer!: (i: Item[]) => void;
		vi.mocked(d.client.myItems).mockImplementation(() => new Promise((r) => (answer = r)));
		await sell(root, { qty: '1', buy: '9' });
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		expect(d.client.createListing).toHaveBeenCalledTimes(1);
		expect(q<HTMLButtonElement>(root, '[type="submit"]').disabled).toBe(true);
		answer([]);
		await flush();
		expect(q<HTMLButtonElement>(root, '[type="submit"]').disabled).toBe(false);
		off();
	});

	it('says why a listing was refused and reads the inventory again', async () => {
		const d = deps({ createListing: vi.fn(async () => Promise.reject(new RequestError('the resource changed', 409, 'conflict'))) }, `?item=${UUID}`);
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		await sell(root, { buy: '9' });
		expect(says(root)).toContain('no longer free to list, so nothing was listed');
		expect(d.client.myItems).toHaveBeenCalledTimes(2);
		off();
	});

	it('clears the sell form when another account signs in', async () => {
		const root = page();
		const off = bindMarketBrowse(root, deps(), async () => {});
		await signIn();
		q<HTMLInputElement>(root, '[name="buy"]').value = '9';
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		expect(q<HTMLInputElement>(root, '[name="buy"]').value).toBe('');
		off();
	});

	it('lists nothing at a price that could mean another figure', async () => {
		const d = deps({}, `?item=${UUID}`);
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		for (const v of [{ buy: '1,5', min: '', qty: '' }, { buy: '', min: '1,5', qty: '' }, { buy: '9', min: '', qty: '2 5' }]) {
			await sell(root, v);
			expect(says(root)).toContain('whole number');
		}
		expect(d.client.createListing).not.toHaveBeenCalled();
		off();
	});

	const as = async (id: string) => {
		$auth.set({ ...$auth.get(), tone: id ? 'auth' : 'anon', id });
		await flush();
	};

	it.each(['before', 'after'])('repeats a listing lost %s its account signed out, once it is back', async (when) => {
		let lose!: () => void;
		const createListing = vi
			.fn()
			.mockImplementationOnce(() => new Promise((_, no) => (lose = () => no(new TypeError('Failed to fetch')))))
			.mockResolvedValue({ id: 77 });
		const d = deps({ createListing }, `?item=${UUID}`);
		let now = NOW;
		d.now = () => now;
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		await sell(root, { qty: '1', buy: '9' });
		if (when === 'before') lose();
		await flush();
		await as('');
		lose();
		await flush();
		expect(says(root)).toBe('');
		expect(q<HTMLInputElement>(root, '[name="buy"]').value).toBe('');
		now += 5_000;
		await signIn();
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		expect(createListing.mock.calls[1]).toEqual(createListing.mock.calls[0]);
		expect(says(root)).toContain('Listing 77 is live');
		off();
	});

	it('forgets a lost listing once another account has signed in', async () => {
		const createListing = vi.fn().mockRejectedValue(new TypeError('Failed to fetch'));
		const d = deps({ createListing }, `?item=${UUID}`);
		let now = NOW;
		d.now = () => now;
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		await sell(root, { qty: '1', buy: '9' });
		await as('');
		await as('u2');
		expect(says(root)).toBe('');
		now += 5_000;
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		await as('');
		await signIn();
		now += 5_000;
		await sell(root, { item: UUID, qty: '1', buy: '9' });
		expect(new Set(createListing.mock.calls.map((c) => c[2])).size).toBe(3);
		expect(new Set(createListing.mock.calls.map((c) => c[1].expires_at)).size).toBe(3);
		off();
	});

	it('shows no item of an account that signed out, and gives the next one its own key', async () => {
		const createListing = vi.fn().mockRejectedValue(new TypeError('Failed to fetch'));
		const d = deps({ createListing }, `?item=${UUID}`);
		const root = page();
		const off = bindMarketBrowse(root, d, async () => {});
		await signIn();
		await sell(root, { buy: '9' });
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(q(root, '[data-mkt-item]').innerHTML).not.toContain(UUID);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		expect(says(root)).toBe('');
		await sell(root, { buy: '9' });
		expect(createListing.mock.calls[1]![2]).not.toBe(createListing.mock.calls[0]![2]);
		off();
	});
});
