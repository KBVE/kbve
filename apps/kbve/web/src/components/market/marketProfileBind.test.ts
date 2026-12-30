// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { MARKET_CACHE, bindMarketProfile, type MarketDeps } from './marketProfileBind';
import type { WatchEntry } from './watchlist';
import type {
	ItemRef,
	MarketListingDetail,
	MarketMyBid,
	MarketMyListing,
} from '@kbve/proto/wallet-schema';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-market-profile data-mk-view="loading">
		<span data-mk-stat="live"></span><span data-mk-stat-note="live"></span>
		<span data-mk-stat="leading"></span><span data-mk-stat-note="leading"></span>
		<span data-mk-stat="won"></span><span data-mk-stat-note="won"></span>
		<span data-mk-stat="watching"></span>
		<div data-mk-ending></div>
		<button data-mk-lf="live" aria-pressed="true"><span data-mk-count="live"></span></button>
		<button data-mk-lf="past" aria-pressed="false"><span data-mk-count="past"></span></button>
		<button data-mk-bf="leading" aria-pressed="true"><span data-mk-count="leading"></span></button>
		<button data-mk-bf="won" aria-pressed="false"><span data-mk-count="won"></span></button>
		<p data-mk-error hidden><span data-mk-error-text></span><button data-mk-retry></button></p>
		<ul data-mk-list="listings" data-sk></ul>
		<div data-mk-empty="listings" hidden><p data-mk-empty-text></p></div>
		<ul data-mk-list="bids" data-sk></ul>
		<div data-mk-empty="bids" hidden><p data-mk-empty-text></p></div>
		<span data-mk-count="watching"></span>
		<ul data-mk-list="watching" data-sk></ul>
		<div data-mk-empty="watching" hidden><p data-mk-empty-text></p></div>
	</div>`;
	return document.querySelector('[data-market-profile]')!;
}

const soon = () => new Date(Date.now() + 3 * 3_600_000).toISOString();

const ref = (id: string, qty: number | null = null): ItemRef => ({
	kind: 'mc_item',
	id,
	qty,
	instance_id: null,
	nbt: null,
});

const LISTING = (): MarketMyListing => ({
	listing_id: 1,
	item_ref: ref('acacia_door', 1),
	currency: 'khash',
	buy_now_price: 500,
	min_bid: null,
	current_bid: null,
	current_bid_account: null,
	buyer_account: null,
	listing_status: 'active',
	expires_at: soon(),
	created_at: '2026-11-01T00:00:00Z',
	settled_at: null,
});
const BID: MarketMyBid = {
	bid_id: 10,
	listing_id: 7,
	amount: 250,
	bid_status: 'active',
	placed_at: '2026-11-20T00:00:00Z',
	settled_at: null,
	escrow_ledger_id: 1,
	refund_ledger_id: null,
};
const DETAIL = (): MarketListingDetail => ({
	listing_id: 7,
	seller_account: 's',
	item_ref: ref('diamond'),
	currency: 'khash',
	buy_now_price: null,
	min_bid: 100,
	current_bid: 250,
	current_bid_id: 10,
	listing_status: 'active',
	expires_at: soon(),
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z',
	settled_at: null,
	bids: [],
});

function watchlist(start: WatchEntry[] = []) {
	let list = [...start];
	const subs = new Set<() => void>();
	return {
		list: () => list,
		remove: (e: WatchEntry) => {
			list = list.filter((x) => x.ref !== e.ref);
			subs.forEach((f) => f());
		},
		subscribe: (fn: () => void) => {
			subs.add(fn);
			return () => subs.delete(fn);
		},
	};
}

function deps(over: Partial<MarketDeps> = {}): MarketDeps {
	return {
		token: async () => 't',
		get: (async (path: string) =>
			path.includes('/me/listings') ? [LISTING()] : path.includes('/me/bids') ? [BID] : DETAIL()) as MarketDeps['get'],
		watchlist: watchlist(),
		...over,
	};
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	for (let i = 0; i < 6; i++) await flush();
};

describe('bindMarketProfile', () => {
	beforeEach(() => {
		localStorage.clear();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('fills stats, rows and the ending list, then caches the answer', async () => {
		const root = page();
		const off = bindMarketProfile(root, deps(), async () => {});
		await signIn();
		expect(root.dataset['mkView']).toBe('ready');
		expect(root.querySelector('[data-mk-stat="live"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-mk-stat="leading"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-mk-stat-note="leading"]')!.textContent).toBe('250 KHash held while you lead');
		expect(root.querySelector('[data-mk-list="listings"]')!.textContent).toContain('Acacia door');
		expect(root.querySelector('[data-mk-list="bids"]')!.textContent).toContain('Diamond');
		expect(root.querySelector('[data-mk-ending]')!.querySelectorAll('li')).toHaveLength(2);
		const cached = JSON.parse(localStorage.getItem(MARKET_CACHE)!);
		expect(cached.user_id).toBe('u1');
		expect(cached.briefs['7'].item_ref.id).toBe('diamond');
		off();
	});

	it('switches the listings filter and says when nothing matches', async () => {
		const root = page();
		const off = bindMarketProfile(root, deps(), async () => {});
		await signIn();
		root.querySelector<HTMLButtonElement>('[data-mk-lf="past"]')!.click();
		expect(root.querySelector('[data-mk-lf="past"]')!.getAttribute('aria-pressed')).toBe('true');
		expect(root.querySelector<HTMLElement>('[data-mk-list="listings"]')!.hidden).toBe(true);
		expect(root.querySelector('[data-mk-empty="listings"]')!.textContent).toBe('No past listings yet.');
		off();
	});

	it('unwatches from the list', async () => {
		const root = page();
		const wl = watchlist([{ kind: 'mc_item', ref: 'stone' }]);
		const off = bindMarketProfile(root, deps({ watchlist: wl }), async () => {});
		await signIn();
		expect(root.querySelector('[data-mk-stat="watching"]')!.textContent).toBe('1');
		root.querySelector<HTMLButtonElement>('[data-mk-unwatch]')!.click();
		expect(root.querySelector('[data-mk-stat="watching"]')!.textContent).toBe('0');
		expect(root.querySelector<HTMLElement>('[data-mk-empty="watching"]')!.hidden).toBe(false);
		off();
	});

	it('keeps the saved copy and says so when the service fails', async () => {
		localStorage.setItem(MARKET_CACHE, JSON.stringify({ user_id: 'u1', listings: [LISTING()], bids: [], briefs: {} }));
		const root = page();
		const off = bindMarketProfile(
			root,
			deps({ get: (async () => { throw new Error('HTTP 503'); }) as MarketDeps['get'] }),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-mk-list="listings"]')!.textContent).toContain('Acacia door');
		expect(root.querySelector<HTMLElement>('[data-mk-error]')!.hidden).toBe(false);
		expect(root.querySelector('[data-mk-error-text]')!.textContent).toMatch(/last saved copy/);
		off();
	});

	it('shows empty states for a new trader', async () => {
		const root = page();
		const off = bindMarketProfile(root, deps({ get: (async () => []) as MarketDeps['get'] }), async () => {});
		await signIn();
		expect(root.querySelector('[data-mk-empty="listings"]')!.textContent).toMatch(/^You have not listed anything/);
		expect(root.querySelector('[data-mk-empty="bids"]')!.textContent).toMatch(/^No bids yet/);
		off();
	});

	it('gates a guest', async () => {
		const root = page();
		const off = bindMarketProfile(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['mkView']).toBe('unauthenticated');
		off();
	});
});
