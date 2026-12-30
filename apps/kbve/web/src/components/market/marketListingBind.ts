import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { finder, setHtml, setRows, setText } from '../dashboard/binder';
import { RequestError } from '../dashboard/sessionFetch';
import { formatKhash } from './format';
import { iconFallback } from './itemIcon';
import { watchEntry } from './marketBrowseView';
import { marketClient, type MarketClient } from './marketClient';
import {
	bidHistoryHtml,
	bidRows,
	can,
	closesText,
	heroHtml,
	marketRefusal,
	parseBid,
	placedText,
	readId,
	type MarketListingDetail,
	type MarketStep,
} from './marketListingView';
import { heldKeys, notSent, outcomeUnknown } from './sendOnce';
import { isWatched, subscribe, toggleWatch, type WatchEntry } from './watchlist';

type View = 'loading' | 'missing' | 'error' | 'ready';

const TICK_MS = 1_000;

export interface ListingDeps {
	client: Pick<MarketClient, 'token' | 'listingDetail' | 'myAccountId' | 'placeBid' | 'buyNow' | 'cancelListing' | 'walletChanged'>;
	watchlist: {
		has: (e: WatchEntry) => boolean;
		toggle: (e: WatchEntry) => void;
		subscribe: (fn: () => void) => () => void;
	};
	now: () => number;
	search: () => string;
	confirm: (text: string) => boolean;
}

interface Act {
	step: MarketStep;
	/** The KHash it takes. */
	amount: number | null;
	run: (token: string) => Promise<unknown>;
	done: () => string;
}

const STALE = 'The latest state of this listing could not load; showing what was last read.';

const liveDeps: ListingDeps = {
	client: marketClient,
	watchlist: { has: isWatched, toggle: (e) => void toggleWatch(e), subscribe },
	now: () => Date.now(),
	search: () => window.location.search,
	confirm: (t) => window.confirm(t),
};

const BUSY_LABEL: Record<MarketStep, string> = { buy: 'Buying…', bid: 'Bidding…', cancel: 'Cancelling…' };

export function bindMarketListing(
	root: HTMLElement,
	deps: ListingDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const id = readId(deps.search());
	const bidForm = $<HTMLFormElement>('[data-mkt-bid-form]');

	let row: MarketListingDetail | null = null;
	let err: string | null = null;
	let authed = false;
	let uid: string | null = null;
	let me: string | null = null;
	let busy: MarketStep | null = null;
	const keys = heldKeys<true>();
	const stepKey = (step: MarketStep, amount: number | null) => `${step}:${amount ?? ''}`;
	let msg: { text: string; tone: 'ok' | 'crit' } | null = null;
	let wasActive = false;
	let disposed = false;

	const setView = (v: View) => {
		root.dataset['mktView'] = v;
		for (const el of root.querySelectorAll<HTMLElement>('[data-mkt-only]'))
			el.hidden = !el.dataset['mktOnly']!.split(' ').includes(v);
	};

	const watched = (r: MarketListingDetail) => {
		const e = watchEntry(r.item_ref);
		return e ? deps.watchlist.has(e) : false;
	};

	const show = (sel: string, on: boolean) => {
		const el = $<HTMLElement>(sel);
		if (el) el.hidden = !on;
	};

	const paintClock = () => {
		if (!row) return;
		const c = closesText(row, deps.now());
		setText($('[data-mkt-closes]'), c.big);
		setText($('[data-mkt-closes-note]'), c.small);
	};

	const paint = () => {
		if (id === null) return setView('missing');
		if (!row) {
			setText($('[data-mkt-status-text]'), err ? `This listing could not load (${err}).` : 'Loading the listing…');
			show('[data-mkt-retry]', Boolean(err));
			return setView(err ? 'error' : 'loading');
		}
		setView('ready');
		const now = deps.now();
		const c = can(row, authed, me, now);
		wasActive = c.active;
		const hero = $('[data-mkt-hero]');
		if (hero) setHtml(hero, heroHtml(row, watched(row)));
		paintClock();

		setText($('[data-mkt-stat="buy"]'), row.buy_now_price !== null ? formatKhash(row.buy_now_price) : 'Auction only');
		setText($('[data-mkt-stat-label="bid"]'), row.current_bid !== null ? 'Top bid' : 'Opening bid');
		setText($('[data-mkt-stat="bid"]'), row.min_bid !== null || row.current_bid !== null ? formatKhash(row.current_bid ?? row.min_bid) : 'Buy now only');
		const bids = bidRows(row);
		setText($('[data-mkt-stat="bids"]'), bids.length.toLocaleString());
		setText($('[data-mkt-stat="next"]'), c.bid || (c.active && row.min_bid !== null) ? formatKhash(c.nextBid) : '—');

		show('[data-mkt-act="buy"]', c.buy);
		const buy = $<HTMLButtonElement>('[data-mkt-buy]');
		if (buy) {
			buy.disabled = busy !== null;
			setText(buy, busy === 'buy' ? BUSY_LABEL.buy : `Buy now for ${formatKhash(row.buy_now_price)}`);
		}
		show('[data-mkt-act="bid"]', c.bid);
		const amount = $<HTMLInputElement>('[data-mkt-amount]');
		if (amount) {
			amount.min = String(c.nextBid);
			amount.placeholder = `${c.nextBid} or more`;
		}
		const bidBtn = $<HTMLButtonElement>('[data-mkt-bid]');
		if (bidBtn) {
			bidBtn.disabled = busy !== null;
			setText(bidBtn, busy === 'bid' ? BUSY_LABEL.bid : 'Place bid');
		}
		show('[data-mkt-act="cancel"]', c.cancel);
		const cancel = $<HTMLButtonElement>('[data-mkt-cancel]');
		if (cancel) {
			cancel.disabled = busy !== null;
			setText(cancel, busy === 'cancel' ? BUSY_LABEL.cancel : 'Cancel listing');
		}
		show('[data-mkt-act="signin"]', c.signIn);
		show('[data-mkt-act="seller"]', c.seller && c.active && !c.cancel);
		show('[data-mkt-act="closed"]', !c.active);
		setText(
			$('[data-mkt-closed-text]'),
			row.listing_status === 'sold'
				? 'This listing sold.'
				: row.listing_status === 'cancelled'
					? 'The seller cancelled this listing.'
					: 'This listing has closed.',
		);

		const note = $<HTMLElement>('[data-mkt-msg]');
		if (note) {
			note.hidden = !msg;
			setText(note, msg?.text ?? '');
			if (msg) note.dataset['tone'] = msg.tone;
		}

		const list = $<HTMLElement>('[data-mkt-bids]');
		if (list) {
			list.removeAttribute('data-sk');
			setRows(list, bids.map(bidHistoryHtml).join(''));
			list.hidden = !bids.length;
		}
		show('[data-mkt-bids-empty]', !bids.length);
	};

	const load = async () => {
		if (id === null) return;
		try {
			const d = await deps.client.listingDetail(id);
			if (disposed) return;
			row = d;
			err = null;
		} catch (e) {
			err = e instanceof Error ? e.message : 'failed';
		}
	};
	const refresh = async () => {
		await load();
		if (!disposed) paint();
	};

	const act = async ({ step, amount, run, done }: Act) => {
		if (busy || !row) return;
		busy = step;
		msg = null;
		paint();
		const who = uid;
		const what = stepKey(step, amount);
		const retried = keys.unsure(what) === true;
		let failed: string | null = null;
		try {
			const token = await deps.client.token();
			if (!token) throw new RequestError('Your session has ended; sign in again.', 401);
			if (uid !== who) throw notSent('Another account signed in, so nothing was sent.');
			keys.sending(what, true);
			await run(token);
			if (uid === who) keys.answered(what);
			if (step !== 'cancel') deps.client.walletChanged();
		} catch (e) {
			failed = marketRefusal(e, step, amount, retried);
			if (!outcomeUnknown(e)) {
				if (!retried) keys.answered(what);
			} else if (uid === who && step !== 'cancel') deps.client.walletChanged();
		}
		if (disposed) return;
		await load();
		if (disposed) return;
		if (uid === who) {
			const text = failed ?? done();
			msg = { text: err ? `${text} ${STALE}` : text, tone: failed || err ? 'crit' : 'ok' };
		}
		busy = null;
		paint();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const star = t.closest<HTMLElement>('[data-mkt-watch]');
		if (star) {
			deps.watchlist.toggle({ kind: star.dataset['mktWatch']!, ref: star.dataset['mktRef']! });
			return;
		}
		if (t.closest('[data-mkt-retry]')) {
			err = null;
			paint();
			void refresh();
			return;
		}
		if (!row || busy) return;
		const lid = row.listing_id;
		if (t.closest('[data-mkt-buy]')) {
			if (!deps.confirm(`Buy this for ${formatKhash(row.buy_now_price)}? The KHash leaves your wallet now.`)) return;
			const key = keys.of(['buy', lid]);
			void act({
				step: 'buy',
				amount: row.buy_now_price,
				run: (tk) => deps.client.buyNow(tk, lid, key),
				done: () => 'Bought. It is yours once the sale settles.',
			});
			return;
		}
		if (t.closest('[data-mkt-cancel]')) {
			if (!deps.confirm('Cancel this listing? Any leading bid is refunded.')) return;
			void act({ step: 'cancel', amount: null, run: (tk) => deps.client.cancelListing(tk, lid), done: () => 'Listing cancelled.' });
		}
	};

	const onBid = (e: SubmitEvent) => {
		e.preventDefault();
		if (!row || busy) return;
		const input = $<HTMLInputElement>('[data-mkt-amount]');
		const parsed = parseBid(input?.value ?? '', row, (n) => keys.unsure(stepKey('bid', n)) === true);
		if (!parsed.ok) {
			msg = { text: parsed.error, tone: 'crit' };
			return paint();
		}
		const lid = row.listing_id;
		const { amount } = parsed;
		const key = keys.of(['bid', lid, amount]);
		let bid = 0;
		void act({
			step: 'bid',
			amount,
			run: async (tk) => {
				bid = (await deps.client.placeBid(tk, lid, amount, key)).id;
				if (input) input.value = '';
			},
			done: () => placedText(row!, bid, amount),
		});
	};

	const onError = (e: Event) => {
		const img = e.target;
		if (img instanceof HTMLImageElement && img.closest('.kbve-item-icon')) iconFallback(img);
	};

	const applyAuth = () => {
		const { tone, id: who } = $auth.get();
		if (tone === 'loading') return;
		authed = tone === 'auth' && Boolean(who);
		const next = authed ? who! : null;
		if (uid !== null && uid !== next) {
			msg = null;
			bidForm?.reset();
		}
		keys.owner(next);
		if (uid !== next) me = null;
		if (!next) {
			uid = null;
			return paint();
		}
		if (uid === next) return;
		uid = next;
		paint();
		void (async () => {
			const token = await deps.client.token();
			const acct = token ? await deps.client.myAccountId(token) : null;
			if (disposed || uid !== who) return;
			me = acct;
			paint();
		})();
	};

	root.addEventListener('click', onClick);
	root.addEventListener('error', onError, true);
	bidForm?.addEventListener('submit', onBid);
	const offWatch = deps.watchlist.subscribe(paint);

	// The clock ticks every second; the actions repaint only when it runs out.
	const timer = window.setInterval(() => {
		if (!row || document.visibilityState !== 'visible') return;
		const active = can(row, authed, me, deps.now()).active;
		if (active !== wasActive) paint();
		else paintClock();
		wasActive = active;
	}, TICK_MS);

	paint();
	void refresh();

	let off: (() => void) | null = null;
	if (id !== null)
		void boot()
			.catch(() => {})
			.then(() => {
				if (!disposed) off = $auth.subscribe(applyAuth);
			});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('error', onError, true);
		bidForm?.removeEventListener('submit', onBid);
		offWatch();
		window.clearInterval(timer);
		off?.();
	};
}
