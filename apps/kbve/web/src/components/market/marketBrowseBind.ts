import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { finder, setHtml, setRows, setText } from '../dashboard/binder';
import { esc } from '../dashboard/html';
import { RequestError } from '../dashboard/sessionFetch';
import type { Item } from '../dashboard/inventoryView';
import { iconFallback } from './itemIcon';
import {
	browseSummary,
	cardHtml,
	filterRows,
	itemOptionsHtml,
	kindCounts,
	parseSell,
	sellable,
	sellRefusalHtml,
	watchEntry,
	type KindFilter,
	type MarketListing,
} from './marketBrowseView';
import { marketClient, type MarketClient, type SellBody } from './marketClient';
import { listingHref } from './marketProfileView';
import { heldKeys, notSent, outcomeUnknown } from './sendOnce';
import { isWatched, subscribe, toggleWatch, type WatchEntry } from './watchlist';

export const PAGE_SIZE = 25;
const TICK_MS = 30_000;

type Sell = 'loading' | 'unauthenticated' | 'ready';

export interface BrowseDeps {
	client: Pick<MarketClient, 'token' | 'listActive' | 'myItems' | 'createListing'>;
	watchlist: {
		has: (e: WatchEntry) => boolean;
		toggle: (e: WatchEntry) => void;
		subscribe: (fn: () => void) => () => void;
	};
	now: () => number;
	search: () => string;
}

const liveDeps: BrowseDeps = {
	client: marketClient,
	watchlist: { has: isWatched, toggle: (e) => void toggleWatch(e), subscribe },
	now: () => Date.now(),
	search: () => window.location.search,
};

export function bindMarketBrowse(
	root: HTMLElement,
	deps: BrowseDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const form = $<HTMLFormElement>('[data-mkt-form]');
	const pick = $<HTMLSelectElement>('[data-mkt-item]');
	const pasted = $<HTMLInputElement>('[data-mkt-item-id]');

	let rows: MarketListing[] = [];
	let loading = true;
	let err: string | null = null;
	let hasMore = false;
	let kind: KindFilter = 'all';
	let uid: string | null = null;
	let items: Item[] | null = null;
	let itemsFailed = false;
	let selling = false;
	/** The closing time is set at the first try, and a repeat of an unanswered listing must send the same one. */
	const keys = heldKeys<SellBody>();
	let disposed = false;
	const wanted = new URLSearchParams(deps.search()).get('item') ?? '';

	const paint = () => {
		const now = deps.now();
		const s = browseSummary(rows, now);
		setText($('[data-mkt-stat="live"]'), loading && !rows.length ? '…' : s.live.toLocaleString());
		setText($('[data-mkt-stat="buy"]'), loading && !rows.length ? '…' : s.buyNow.toLocaleString());
		setText($('[data-mkt-stat="auction"]'), loading && !rows.length ? '…' : s.auctions.toLocaleString());
		setText($('[data-mkt-stat="closing"]'), loading && !rows.length ? '…' : s.closing.toLocaleString());
		setText($('[data-mkt-stat-note="live"]'), hasMore ? 'More past the first page' : 'Active listings');

		const counts = kindCounts(rows);
		for (const k of Object.keys(counts) as KindFilter[])
			setText($(`[data-mkt-count="${k}"]`), rows.length ? String(counts[k]) : '');

		const shown = filterRows(rows, kind);
		const list = $<HTMLElement>('[data-mkt-list]');
		if (list) {
			list.toggleAttribute('data-sk', loading && !rows.length);
			setRows(list, shown.map((r) => cardHtml(r, cardWatched(r), now)).join(''));
			list.hidden = !shown.length && !(loading && !rows.length);
		}
		setText($('[data-mkt-shown]'), rows.length ? `${shown.length} of ${rows.length} shown` : '');

		const empty = $<HTMLElement>('[data-mkt-empty]');
		if (empty) {
			const text =
				loading || (err && !rows.length)
					? ''
					: !rows.length
						? 'No active listings yet. Check back soon, or list something of your own below.'
						: !shown.length
							? 'No active listings match this filter.'
							: '';
			empty.hidden = !text;
			setText(empty.querySelector('[data-mkt-empty-text]'), text);
		}

		const failed = $<HTMLElement>('[data-mkt-error]');
		if (failed) {
			failed.hidden = !err;
			setText($('[data-mkt-error-text]'), err ? `Listings could not load (${err}).` : '');
		}

		const more = $<HTMLButtonElement>('[data-mkt-more]');
		const moreCell = $<HTMLElement>('[data-mkt-more-cell]');
		if (moreCell) moreCell.hidden = !hasMore;
		if (more) {
			more.disabled = loading;
			setText(more, loading ? 'Loading…' : 'Load more');
		}
		const refresh = $<HTMLButtonElement>('[data-mkt-refresh]');
		if (refresh) refresh.disabled = loading;
	};

	const cardWatched = (r: MarketListing) => {
		const e = watchEntry(r.item_ref);
		return e ? deps.watchlist.has(e) : false;
	};

	const load = async (after?: MarketListing) => {
		loading = true;
		err = null;
		paint();
		try {
			const page = await deps.client.listActive(PAGE_SIZE, after);
			if (disposed) return;
			rows = after ? [...rows, ...page] : page;
			hasMore = page.length === PAGE_SIZE;
		} catch (e) {
			err = e instanceof Error ? e.message : 'failed';
		}
		loading = false;
		if (!disposed) paint();
	};

	const setSell = (v: Sell) => {
		for (const el of root.querySelectorAll<HTMLElement>('[data-mkt-sell]')) el.hidden = el.dataset['mktSell'] !== v;
	};

	const sellMsg = (html: string, tone: 'ok' | 'crit' | '' = '') => {
		const msg = $<HTMLElement>('[data-mkt-sell-msg]');
		if (!msg) return;
		setHtml(msg, html);
		msg.hidden = !html;
		if (tone) msg.dataset['tone'] = tone;
		else delete msg.dataset['tone'];
	};

	const paintItems = () => {
		if (pick) {
			pick.hidden = itemsFailed;
			pick.disabled = items === null;
			const current = pick.value || wanted;
			setHtml(pick, items === null ? '<option value="">Loading your inventory…</option>' : itemOptionsHtml(items, current));
		}
		if (pasted) pasted.hidden = !itemsFailed;
		setText($('[data-mkt-item-note]'), itemsFailed ? 'Your inventory could not load; paste the item id from it instead.' : '');
		paintQty();
	};

	const selected = () => items?.find((i) => i.item_id === pick?.value);

	const paintQty = () => {
		const it = selected();
		setText($('[data-mkt-qty-note]'), it && it.qty > 1 ? `Up to ${it.qty.toLocaleString()}. Blank lists the whole stack.` : 'Blank lists the whole stack.');
	};

	const loadItems = async () => {
		const id = uid;
		const token = await deps.client.token();
		if (disposed || id !== uid) return;
		try {
			if (!token) throw new Error('no session');
			items = sellable(await deps.client.myItems(token));
			itemsFailed = false;
		} catch {
			items = [];
			itemsFailed = true;
		}
		if (!disposed && id === uid) paintItems();
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (uid !== null && uid !== id) {
			form?.reset();
			sellMsg('');
			items = null;
			itemsFailed = false;
			paintItems();
		}
		if (tone !== 'auth' || !id) {
			uid = null;
			setSell('unauthenticated');
			return;
		}
		setSell('ready');
		if (uid === id) return;
		uid = id;
		keys.owner(id);
		items = null;
		paintItems();
		void loadItems();
	};

	const onSubmit = async (e: SubmitEvent) => {
		e.preventDefault();
		if (!form || selling) return;
		const data = new FormData(form);
		const value = (k: string) => String(data.get(k) ?? '');
		const parsed = parseSell(
			{ item: itemsFailed ? value('item_id') : value('item'), qty: value('qty'), buy: value('buy'), min: value('min'), duration: value('duration') },
			deps.now(),
			selected(),
		);
		if (!parsed.ok) return sellMsg(esc(parsed.error), 'crit');
		const entry = JSON.stringify({ ...parsed.body, expires_at: value('duration') });
		const before = keys.unsure(entry);
		const retried = before !== undefined && Date.parse(before.expires_at) > deps.now();
		const body = retried ? before : parsed.body;
		const who = uid;
		const button = form.querySelector<HTMLButtonElement>('[type="submit"]');
		selling = true;
		if (button) {
			button.disabled = true;
			button.textContent = 'Listing…';
		}
		sellMsg('');
		try {
			const token = await deps.client.token();
			if (!token) throw new RequestError('Your session has ended; sign in again.', 401);
			if (uid !== who) throw notSent('Another account signed in, so nothing was sent.');
			const key = keys.of(body);
			keys.sending(entry, body);
			const { id } = await deps.client.createListing(token, body, key);
			if (disposed) return;
			// An answer nobody was shown stays unanswered, for the same account to repeat.
			if (uid === who) {
				keys.drop(body);
				keys.answered(entry);
				form.reset();
				sellMsg(`Listing ${esc(id)} is live. <a href="${listingHref(id)}">View it</a>`, 'ok');
			}
			// Still busy: until the item is seen to be gone, a second press would list more of it.
			await Promise.all([loadItems(), load()]);
		} catch (x) {
			const refused = !outcomeUnknown(x) && !retried;
			if (refused) {
				keys.drop(body);
				keys.answered(entry);
			}
			if (disposed || uid !== who) return;
			sellMsg(sellRefusalHtml(x, retried), 'crit');
			if (refused) await loadItems();
		} finally {
			selling = false;
			if (button) {
				button.disabled = false;
				button.textContent = 'List it';
			}
		}
	};

	const press = (value: string) => {
		for (const b of root.querySelectorAll<HTMLElement>('[data-mkt-kind]'))
			b.setAttribute('aria-pressed', String(b.dataset['mktKind'] === value));
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const star = t.closest<HTMLElement>('[data-mkt-watch]');
		if (star) {
			e.preventDefault();
			deps.watchlist.toggle({ kind: star.dataset['mktWatch']!, ref: star.dataset['mktRef']! });
			return;
		}
		const k = t.closest<HTMLElement>('[data-mkt-kind]');
		if (k) {
			kind = k.dataset['mktKind'] as KindFilter;
			press(kind);
			return paint();
		}
		if (t.closest('[data-mkt-more]')) {
			const tail = rows[rows.length - 1];
			if (tail && !loading) void load(tail);
			return;
		}
		if (t.closest('[data-mkt-refresh], [data-mkt-retry]') && !loading) void load();
	};

	const onError = (e: Event) => {
		const img = e.target;
		if (img instanceof HTMLImageElement && img.closest('.kbve-item-icon')) iconFallback(img);
	};

	root.addEventListener('click', onClick);
	root.addEventListener('error', onError, true);
	form?.addEventListener('submit', onSubmit);
	const onPick = () => paintQty();
	pick?.addEventListener('change', onPick);
	const offWatch = deps.watchlist.subscribe(paint);
	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && rows.length) paint();
	}, TICK_MS);

	paint();
	void load();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('error', onError, true);
		form?.removeEventListener('submit', onSubmit);
		pick?.removeEventListener('change', onPick);
		offWatch();
		window.clearInterval(timer);
		off?.();
	};
}
