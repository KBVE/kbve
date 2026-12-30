// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { RequestError } from '../dashboard/sessionFetch';
import { bindMarketListing, type ListingDeps } from './marketListingBind';
import type { MarketListingDetail } from './marketListingView';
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
	for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
};
const NOW = Date.parse('2026-11-22T12:00:00Z');

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-market-listing data-mkt-view="loading">
		<div data-mkt-hero data-mkt-only="ready" hidden></div>
		<h1 data-mkt-only="loading error missing">Listing</h1>
		<span data-mkt-closes></span><span data-mkt-closes-note></span>
		<div data-mkt-only="loading error"><p data-mkt-status-text></p><button data-mkt-retry hidden></button></div>
		<div data-mkt-only="missing" hidden></div>
		<span data-mkt-stat="buy"></span><span data-mkt-stat-label="bid"></span><span data-mkt-stat="bid"></span>
		<span data-mkt-stat="bids"></span><span data-mkt-stat="next"></span>
		<div data-mkt-act="buy" hidden><button data-mkt-buy></button></div>
		<form data-mkt-act="bid" data-mkt-bid-form hidden><input data-mkt-amount /><button type="submit" data-mkt-bid></button></form>
		<div data-mkt-act="cancel" hidden><button data-mkt-cancel></button></div>
		<div data-mkt-act="seller" hidden></div>
		<div data-mkt-act="signin" hidden></div>
		<div data-mkt-act="closed" hidden><p data-mkt-closed-text></p></div>
		<p data-mkt-msg hidden></p>
		<ul data-mkt-bids data-sk></ul>
		<div data-mkt-bids-empty hidden></div>
	</div>`;
	return document.querySelector('[data-market-listing]')!;
}

const detail = (over: Partial<MarketListingDetail> = {}): MarketListingDetail => ({
	listing_id: 9,
	seller_account: 'seller',
	item_ref: ref({ kind: 'mc_item', id: 'golden_apple' }),
	currency: 'khash',
	buy_now_price: 900,
	min_bid: 100,
	current_bid: 120,
	current_bid_id: 3,
	listing_status: 'active',
	expires_at: new Date(NOW + 7_200_000).toISOString(),
	created_at: new Date(NOW - 3_600_000).toISOString(),
	updated_at: new Date(NOW).toISOString(),
	settled_at: null,
	bids: [{ bid_id: 1, amount: 120, status: 'active', placed_at: new Date(NOW - 60_000).toISOString() }],
	...over,
});

function deps(over: Partial<ListingDeps['client']> = {}, search = '?id=9', account = 'buyer') {
	const client = {
		token: async () => 't',
		listingDetail: vi.fn(async () => detail()),
		myAccountId: vi.fn(async () => account),
		placeBid: vi.fn(async () => ({ id: 1 })),
		buyNow: vi.fn(async () => ({ id: 2 })),
		cancelListing: vi.fn(async () => undefined),
		walletChanged: vi.fn(),
		...over,
	};
	const d: ListingDeps = {
		client,
		watchlist: { has: () => false, toggle: vi.fn(), subscribe: () => () => {} },
		now: () => NOW,
		search: () => search,
		confirm: () => true,
	};
	return { d, client };
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	await flush();
};

const q = <T extends Element = HTMLElement>(root: HTMLElement, sel: string) => root.querySelector<T>(sel)!;

describe('bindMarketListing', () => {
	beforeEach(() => {
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('asks for an id when the page has none', async () => {
		const root = page();
		const { d, client } = deps({}, '');
		const off = bindMarketListing(root, d, async () => {});
		await flush();
		expect(root.dataset['mktView']).toBe('missing');
		expect(q(root, '[data-mkt-only="missing"]').hidden).toBe(false);
		expect(client.listingDetail).not.toHaveBeenCalled();
		off();
	});

	it('draws the listing and asks a visitor to sign in', async () => {
		const root = page();
		const off = bindMarketListing(root, deps().d, async () => {});
		await flush();
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['mktView']).toBe('ready');
		expect(q(root, '[data-mkt-hero]').textContent).toContain('Golden apple');
		expect(q(root, '[data-mkt-closes]').textContent).toBe('2h 0m');
		expect(q(root, '[data-mkt-stat-label="bid"]').textContent).toBe('Top bid');
		expect(q(root, '[data-mkt-stat="next"]').textContent).toBe('121 KHash');
		expect(q(root, '[data-mkt-act="signin"]').hidden).toBe(false);
		expect(q(root, '[data-mkt-act="buy"]').hidden).toBe(true);
		expect(q(root, '[data-mkt-bids]').querySelectorAll('li')).toHaveLength(1);
		off();
	});

	it('buys, tells the wallet and re-reads the listing', async () => {
		const root = page();
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		expect(q(root, '[data-mkt-act="buy"]').hidden).toBe(false);
		vi.mocked(client.listingDetail).mockResolvedValue(detail({ listing_status: 'sold', settled_at: new Date(NOW).toISOString() }));
		q<HTMLButtonElement>(root, '[data-mkt-buy]').click();
		await flush();
		expect(client.buyNow).toHaveBeenCalledWith('t', 9, expect.any(String));
		expect(client.walletChanged).toHaveBeenCalled();
		expect(q(root, '[data-mkt-msg]').textContent).toContain('Bought');
		expect(q(root, '[data-mkt-act="buy"]').hidden).toBe(true);
		expect(q(root, '[data-mkt-act="closed"]').hidden).toBe(false);
		expect(q(root, '[data-mkt-closed-text]').textContent).toBe('This listing sold.');
		off();
	});

	it('refuses a bid under the minimum and places one at it', async () => {
		const root = page();
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		const amount = q<HTMLInputElement>(root, '[data-mkt-amount]');
		const form = q<HTMLFormElement>(root, '[data-mkt-bid-form]');
		amount.value = '120';
		form.dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
		expect(client.placeBid).not.toHaveBeenCalled();
		expect(q(root, '[data-mkt-msg]').textContent).toBe('Bid at least 121 KHash.');
		amount.value = '121';
		form.dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
		expect(client.placeBid).toHaveBeenCalledWith('t', 9, 121, expect.any(String));
		expect(amount.value).toBe('');
		expect(q(root, '[data-mkt-msg]').dataset['tone']).toBe('ok');
		off();
	});

	it('shows the service refusal', async () => {
		const root = page();
		const { d } = deps({ buyNow: vi.fn(async () => Promise.reject(new RequestError('insufficient funds', 402, 'insufficient_funds'))) });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		q<HTMLButtonElement>(root, '[data-mkt-buy]').click();
		await flush();
		expect(q(root, '[data-mkt-msg]').textContent).toBe('Your wallet does not hold 900 KHash, so nothing was sent.');
		expect(q(root, '[data-mkt-msg]').dataset['tone']).toBe('crit');
		off();
	});

	it('gives the seller cancel and nothing to buy', async () => {
		const root = page();
		const { d, client } = deps({}, '?id=9', 'seller');
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		expect(q(root, '[data-mkt-act="cancel"]').hidden).toBe(false);
		expect(q(root, '[data-mkt-act="buy"]').hidden).toBe(true);
		expect(q(root, '[data-mkt-act="bid"]').hidden).toBe(true);
		q<HTMLButtonElement>(root, '[data-mkt-cancel]').click();
		await flush();
		expect(client.cancelListing).toHaveBeenCalledWith('t', 9);
		expect(client.walletChanged).not.toHaveBeenCalled();
		off();
	});

	it('does nothing when the buyer backs out of the confirm', async () => {
		const root = page();
		const { d, client } = deps();
		d.confirm = () => false;
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		q<HTMLButtonElement>(root, '[data-mkt-buy]').click();
		await flush();
		expect(client.buyNow).not.toHaveBeenCalled();
		off();
	});

	it('offers a retry when the listing will not load', async () => {
		const root = page();
		const { d, client } = deps({ listingDetail: vi.fn().mockRejectedValueOnce(new Error('HTTP 404')).mockResolvedValue(detail()) });
		const off = bindMarketListing(root, d, async () => {});
		await flush();
		expect(root.dataset['mktView']).toBe('error');
		expect(q(root, '[data-mkt-status-text]').textContent).toBe('This listing could not load (HTTP 404).');
		q<HTMLButtonElement>(root, '[data-mkt-retry]').click();
		await flush();
		expect(client.listingDetail).toHaveBeenCalledTimes(2);
		expect(root.dataset['mktView']).toBe('ready');
		off();
	});

	const LOST = new TypeError('Failed to fetch');
	const msg = (root: HTMLElement) => q(root, '[data-mkt-msg]').textContent;
	const bid = async (root: HTMLElement, amount: number) => {
		q<HTMLInputElement>(root, '[data-mkt-amount]').value = String(amount);
		q(root, '[data-mkt-bid-form]').dispatchEvent(new Event('submit', { cancelable: true }));
		await flush();
	};
	const buy = async (root: HTMLElement) => {
		q<HTMLButtonElement>(root, '[data-mkt-buy]').click();
		await flush();
	};
	const placed = (amount: number, status: string) =>
		detail({ current_bid: amount, current_bid_id: 1, bids: [{ bid_id: 1, amount, status, placed_at: new Date(NOW).toISOString() }] as MarketListingDetail['bids'] });

	it('repeats a lost purchase under one key and says the outcome is not known', async () => {
		const root = page();
		const buyNow = vi.fn().mockRejectedValueOnce(LOST).mockResolvedValue({ id: 2 });
		const { d, client } = deps({ buyNow });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		await buy(root);
		expect(msg(root)).toContain('it is not known whether your purchase went through');
		expect(msg(root)).toContain('My Marketplace');
		expect(client.walletChanged).toHaveBeenCalled();
		await buy(root);
		expect(buyNow.mock.calls[1]![2]).toBe(buyNow.mock.calls[0]![2]);
		expect(msg(root)).toContain('Bought');
		off();
	});

	it('repeats a lost bid under one key though it now is the top bid, and a raise is a new bid', async () => {
		const root = page();
		const placeBid = vi.fn().mockRejectedValueOnce(LOST).mockResolvedValue({ id: 1 });
		const { d, client } = deps({ placeBid });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		vi.mocked(client.listingDetail).mockResolvedValue(placed(150, 'active'));
		await bid(root, 150);
		expect(msg(root)).toContain('it is not known whether your bid of 150 KHash went through');
		expect(q<HTMLInputElement>(root, '[data-mkt-amount]').value).toBe('150');
		await bid(root, 150);
		expect(msg(root)).toContain('You lead at 150 KHash');
		await bid(root, 150);
		expect(msg(root)).toBe('Bid at least 151 KHash.');
		await bid(root, 200);
		const keys = placeBid.mock.calls.map((c) => c[3]);
		expect(keys).toHaveLength(3);
		expect(keys[1]).toBe(keys[0]);
		expect(keys[2]).not.toBe(keys[0]);
		off();
	});

	it('does not claim the lead for a bid that was outbid meanwhile', async () => {
		const root = page();
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		vi.mocked(client.listingDetail).mockResolvedValue(detail({ ...placed(150, 'outbid'), current_bid: 160, current_bid_id: 8 }));
		await bid(root, 150);
		expect(msg(root)).toContain('has since been outbid');
		off();
	});

	it('stays busy after a bid until the listing is read again', async () => {
		const root = page();
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		let answer!: (r: MarketListingDetail) => void;
		vi.mocked(client.listingDetail).mockImplementation(() => new Promise((r) => (answer = r)));
		await bid(root, 150);
		expect(q<HTMLButtonElement>(root, '[data-mkt-bid]').disabled).toBe(true);
		await bid(root, 160);
		expect(client.placeBid).toHaveBeenCalledTimes(1);
		answer(placed(150, 'active'));
		await flush();
		expect(q<HTMLButtonElement>(root, '[data-mkt-bid]').disabled).toBe(false);
		off();
	});

	it('keeps the result when the listing cannot be read again', async () => {
		const root = page();
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		vi.mocked(client.listingDetail).mockRejectedValue(new Error('HTTP 502'));
		await buy(root);
		expect(msg(root)).toContain('Bought');
		expect(msg(root)).toContain('could not load');
		off();
	});

	it('says a refused retry of a lost press may have gone through', async () => {
		const root = page();
		const buyNow = vi.fn().mockRejectedValueOnce(LOST).mockRejectedValue(new RequestError('the resource changed', 409, 'conflict'));
		const { d } = deps({ buyNow });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		await buy(root);
		await buy(root);
		expect(msg(root)).toContain('your earlier try went through');
		off();
	});

	it('sends nothing for the first account, and drops its bid, once another signs in', async () => {
		const root = page();
		let give!: (t: string) => void;
		const { d, client } = deps();
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		client.token = () => new Promise<string>((r) => (give = r));
		await bid(root, 150);
		const first = give;
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		first('t2');
		await flush();
		expect(client.placeBid).not.toHaveBeenCalled();
		expect(q<HTMLInputElement>(root, '[data-mkt-amount]').value).toBe('');
		expect(q(root, '[data-mkt-msg]').hidden).toBe(true);
		off();
	});

	it('gives the next account its own keys for the same bid and purchase', async () => {
		const root = page();
		const buyNow = vi.fn().mockRejectedValue(LOST);
		const placeBid = vi.fn().mockRejectedValue(LOST);
		const { d } = deps({ buyNow, placeBid });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		await buy(root);
		await bid(root, 150);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		await buy(root);
		await bid(root, 150);
		expect(buyNow.mock.calls[1]![2]).not.toBe(buyNow.mock.calls[0]![2]);
		expect(placeBid.mock.calls[1]![3]).not.toBe(placeBid.mock.calls[0]![3]);
		off();
	});

	const as = async (id: string) => {
		$auth.set({ ...$auth.get(), tone: id ? 'auth' : 'anon', id });
		await flush();
	};

	it.each(['before', 'after'])('repeats a bid lost %s its account signed out, though it now is the top bid', async (when) => {
		const root = page();
		let lose!: () => void;
		const placeBid = vi
			.fn()
			.mockImplementationOnce(() => new Promise((_, no) => (lose = () => no(LOST))))
			.mockResolvedValue({ id: 1 });
		const { d, client } = deps({ placeBid });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		vi.mocked(client.listingDetail).mockResolvedValue(placed(150, 'active'));
		await bid(root, 150);
		if (when === 'before') lose();
		await flush();
		await as('');
		lose();
		await flush();
		expect(q(root, '[data-mkt-msg]').hidden).toBe(true);
		expect(q<HTMLInputElement>(root, '[data-mkt-amount]').value).toBe('');
		await signIn();
		await bid(root, 150);
		expect(placeBid.mock.calls[1]).toEqual(placeBid.mock.calls[0]);
		expect(msg(root)).toContain('You lead at 150 KHash');
		off();
	});

	it('says after a sign-out that a refused retry may have gone through, but not to another account', async () => {
		const root = page();
		const buyNow = vi.fn().mockRejectedValueOnce(LOST).mockRejectedValue(new RequestError('the resource changed', 409, 'conflict'));
		const { d } = deps({ buyNow });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		await buy(root);
		await as('');
		await signIn();
		await buy(root);
		expect(buyNow.mock.calls[1]![2]).toBe(buyNow.mock.calls[0]![2]);
		expect(msg(root)).toContain('your earlier try went through');
		await as('');
		await as('u2');
		expect(q(root, '[data-mkt-msg]').hidden).toBe(true);
		await buy(root);
		expect(buyNow.mock.calls[2]![2]).not.toBe(buyNow.mock.calls[0]![2]);
		expect(msg(root)).not.toContain('earlier try');
		off();
	});

	it('holds another account to the minimum after a lost top bid', async () => {
		const root = page();
		const placeBid = vi.fn().mockRejectedValue(LOST);
		const { d, client } = deps({ placeBid });
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		vi.mocked(client.listingDetail).mockResolvedValue(placed(150, 'active'));
		await bid(root, 150);
		await as('');
		await as('u2');
		await bid(root, 150);
		expect(placeBid).toHaveBeenCalledTimes(1);
		expect(msg(root)).toBe('Bid at least 151 KHash.');
		off();
	});

	it('refuses a bid of 1,5 and reads 1,500 as it is written', async () => {
		const root = page();
		const { d, client } = deps();
		vi.mocked(client.listingDetail).mockResolvedValue(detail({ buy_now_price: null, min_bid: 1, current_bid: null }));
		const off = bindMarketListing(root, d, async () => {});
		await signIn();
		const typed = async (v: string) => {
			q<HTMLInputElement>(root, '[data-mkt-amount]').value = v;
			q(root, '[data-mkt-bid-form]').dispatchEvent(new Event('submit', { cancelable: true }));
			await flush();
		};
		await typed('1,5');
		expect(client.placeBid).not.toHaveBeenCalled();
		await typed('1,500');
		expect(client.placeBid).toHaveBeenCalledWith('t', 9, 1500, expect.any(String));
		off();
	});
});
