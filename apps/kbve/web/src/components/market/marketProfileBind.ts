import { $auth } from '@kbve/droid/state/auth';
import {
	MarketListingDetailSchema,
	MarketMyBidSchema,
	MarketMyListingSchema,
} from '@kbve/proto/wallet-schema';
import { initSupa } from '@/lib/supa';
import { setHtml, setRows, finder, setText } from '../dashboard/binder';
import { get, sessionToken } from '../dashboard/sessionFetch';
import { getWatchList, removeFromWatch, subscribe, type WatchEntry } from './watchlist';
import {
	bidRowHtml,
	endingHtml,
	endingSoonest,
	filterBids,
	filterListings,
	listingRowHtml,
	summary,
	watchRowHtml,
	type BidFilter,
	type ListingBrief,
	type ListingFilter,
	type MyBid,
	type MyListing,
} from './marketProfileView';

type View = 'loading' | 'unauthenticated' | 'ready';

export const MARKET_CACHE = 'cache:market:me';
const LIMIT = 100;
// Each bid names only its listing; the item and its closing time come from
// one public detail read per listing, so the newest few are enough.
const BRIEFS = 30;
const TICK_MS = 30_000;

interface Snap {
	user_id: string;
	listings: MyListing[];
	bids: MyBid[];
	briefs: Record<number, ListingBrief>;
}

export interface MarketDeps {
	token: () => Promise<string | null>;
	get: <T>(path: string, token: string) => Promise<T>;
	watchlist: {
		list: () => WatchEntry[];
		remove: (e: WatchEntry) => void;
		subscribe: (fn: () => void) => () => void;
	};
}

const liveDeps: MarketDeps = {
	token: sessionToken,
	get,
	watchlist: { list: getWatchList, remove: removeFromWatch, subscribe },
};

export function bindMarketProfile(
	root: HTMLElement,
	deps: MarketDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let uid: string | null = null;
	let snap: Snap | null = null;
	let err: string | null = null;
	let watch = deps.watchlist.list();
	let lf: ListingFilter = 'live';
	let bf: BidFilter = 'leading';
	let disposed = false;

	const setView = (v: View) => {
		if (v === 'unauthenticated') document.documentElement.removeAttribute('data-session-hint');
		root.dataset['mkView'] = v;
	};

	const section = (key: string, html: string, empty: string | null) => {
		const list = $<HTMLElement>(`[data-mk-list="${key}"]`);
		if (list) {
			list.removeAttribute('data-sk');
			setRows(list, html);
			list.hidden = !html;
		}
		const box = $<HTMLElement>(`[data-mk-empty="${key}"]`);
		if (box) {
			box.hidden = empty === null;
			setText(box.querySelector('[data-mk-empty-text]'), empty ?? '');
		}
	};

	const paintWatch = () => {
		setText($('[data-mk-stat="watching"]'), watch.length.toLocaleString());
		setText($('[data-mk-count="watching"]'), String(watch.length));
		section(
			'watching',
			watch.map(watchRowHtml).join(''),
			watch.length ? null : 'Nothing watched yet. Star an item in the Minecraft item browser and it waits for you here.',
		);
	};

	const paint = () => {
		paintWatch();
		const failed = $<HTMLElement>('[data-mk-error]');
		if (failed) {
			failed.hidden = !err;
			setText(
				$('[data-mk-error-text]'),
				!err ? '' : snap ? 'Showing your last saved copy; the latest could not load.' : `Marketplace unavailable (${err}).`,
			);
		}
		if (!snap) return;
		const s = summary(snap.listings, snap.bids, watch.length);
		setText($('[data-mk-stat="live"]'), s.live.toLocaleString());
		setText($('[data-mk-stat-note="live"]'), s.sold ? `${s.sold.toLocaleString()} sold so far` : s.live ? 'None sold yet' : 'Nothing listed right now');
		setText($('[data-mk-stat="leading"]'), s.leading.toLocaleString());
		setText($('[data-mk-stat-note="leading"]'), s.leading ? `${s.escrow.toLocaleString()} KHash held while you lead` : 'No bids out');
		setText($('[data-mk-stat="won"]'), s.won.toLocaleString());
		setText($('[data-mk-stat-note="won"]'), s.outbid ? `Outbid on ${s.outbid.toLocaleString()}` : 'Auctions you took');

		const live = filterListings(snap.listings, 'live').length;
		setText($('[data-mk-count="live"]'), String(live));
		setText($('[data-mk-count="past"]'), String(snap.listings.length - live));
		setText($('[data-mk-count="leading"]'), String(s.leading));
		setText($('[data-mk-count="won"]'), String(s.won));
		setText($('[data-mk-count="all"]'), String(snap.bids.length));

		const ending = endingSoonest(snap.listings, snap.bids, snap.briefs, Date.now());
		const aside = $('[data-mk-ending]');
		if (aside)
			setHtml(
				aside,
				ending.length
					? `<ol class="mk-ends">${ending.map(endingHtml).join('')}</ol>`
					: '<p class="mk-ending__none">Nothing running. Your live listings and leading bids show here with their time left.</p>',
			);

		const listings = filterListings(snap.listings, lf);
		section(
			'listings',
			listings.map(listingRowHtml).join(''),
			listings.length
				? null
				: snap.listings.length
					? lf === 'live'
						? 'Nothing live right now.'
						: 'No past listings yet.'
					: 'You have not listed anything. List an item from your inventory and it shows up here.',
		);

		const bids = filterBids(snap.bids, bf);
		section(
			'bids',
			bids.map((b) => bidRowHtml(b, snap!.briefs[b.listing_id])).join(''),
			bids.length
				? null
				: snap.bids.length
					? bf === 'leading'
						? 'You are not leading any auction right now.'
						: 'No wins yet.'
					: 'No bids yet. Bids you place in the marketplace show up here.',
		);
	};

	const briefs = async (bids: MyBid[], token: string, known: Record<number, ListingBrief>) => {
		const ids = [...new Set(bids.map((b) => b.listing_id))].slice(0, BRIEFS);
		const pairs = await Promise.all(
			ids.map(async (id) => {
				try {
					const d = MarketListingDetailSchema.parse(
						await deps.get<unknown>(`/api/v1/market/listings/${id}`, token),
					);
					const b: ListingBrief = {
						item_ref: d.item_ref,
						listing_status: d.listing_status,
						expires_at: d.expires_at,
						current_bid: d.current_bid,
					};
					return [id, b] as const;
				} catch {
					return known[id] ? ([id, known[id]] as const) : null;
				}
			}),
		);
		const out: Record<number, ListingBrief> = {};
		for (const p of pairs) if (p) out[p[0]] = p[1];
		return out;
	};

	const save = () => {
		try {
			localStorage.setItem(MARKET_CACHE, JSON.stringify(snap));
		} catch {
			/* quota */
		}
	};

	const load = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			err = 'no session';
			return paint();
		}
		try {
			const [listings, bids] = await Promise.all([
				deps
					.get<unknown>(`/api/v1/market/me/listings?limit=${LIMIT}`, token)
					.then((r) => MarketMyListingSchema.array().parse(r)),
				deps
					.get<unknown>(`/api/v1/market/me/bids?limit=${LIMIT}`, token)
					.then((r) => MarketMyBidSchema.array().parse(r)),
			]);
			if (disposed || uid !== id) return;
			const known = snap?.briefs ?? {};
			snap = { user_id: id, listings, bids, briefs: known };
			err = null;
			paint();
			const got = await briefs(bids, token, known);
			if (disposed || uid !== id || !snap) return;
			snap = { ...snap, briefs: got };
			save();
		} catch (e) {
			err = e instanceof Error ? e.message : 'failed';
		}
		paint();
	};

	// The last answer paints first, so a return visit shows listings before
	// the wallet service has answered.
	const seed = (id: string) => {
		try {
			const c = JSON.parse(localStorage.getItem(MARKET_CACHE) || 'null') as Snap | null;
			if (c?.user_id === id && Array.isArray(c.listings) && Array.isArray(c.bids))
				snap = { ...c, briefs: c.briefs ?? {} };
		} catch {
			/* unreadable */
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			snap = null;
			setView('unauthenticated');
			return;
		}
		setView('ready');
		if (uid === id) return;
		uid = id;
		seed(id);
		paint();
		void load(id);
	};

	const press = (attr: string, value: string) => {
		for (const b of root.querySelectorAll<HTMLElement>(`[${attr}]`))
			b.setAttribute('aria-pressed', String(b.getAttribute(attr) === value));
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const l = t.closest<HTMLElement>('[data-mk-lf]');
		if (l) {
			lf = l.dataset['mkLf'] as ListingFilter;
			press('data-mk-lf', lf);
			return paint();
		}
		const b = t.closest<HTMLElement>('[data-mk-bf]');
		if (b) {
			bf = b.dataset['mkBf'] as BidFilter;
			press('data-mk-bf', bf);
			return paint();
		}
		const un = t.closest<HTMLElement>('[data-mk-unwatch]');
		if (un) {
			deps.watchlist.remove({ kind: un.dataset['mkUnwatch']!, ref: un.dataset['mkRef']! });
			return;
		}
		const retry = t.closest<HTMLButtonElement>('[data-mk-retry]');
		if (retry && uid) {
			retry.disabled = true;
			retry.textContent = 'Trying…';
			void load(uid).finally(() => {
				retry.disabled = false;
				retry.textContent = 'Try again';
			});
		}
	};
	root.addEventListener('click', onClick);

	const offWatch = deps.watchlist.subscribe(() => {
		watch = deps.watchlist.list();
		paint();
	});

	// Countdowns read the clock, so they repaint while the page is open.
	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && snap) paint();
	}, TICK_MS);

	const early = $auth.get();
	if (early.tone === 'auth' && early.id) seed(early.id);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		offWatch();
		window.clearInterval(timer);
		off?.();
	};
}
