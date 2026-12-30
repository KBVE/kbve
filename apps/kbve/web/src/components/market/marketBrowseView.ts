import { esc } from '../dashboard/html';
import { itemName, type Item } from '../dashboard/inventoryView';
import type { MarketListing } from './api';
import { countdown, formatCountdown } from './countdown';
import { enchantDef, formatEnchant, parseEnchants } from './enchants';
import { formatKhash, wholeAmount } from './format';
import { itemIconHtml } from './itemIcon';
import { listingHref, refName } from './marketProfileView';
import { RequestError } from '../dashboard/sessionFetch';
import { outcomeUnknown } from './sendOnce';
import type { WatchEntry } from './watchlist';

export type { MarketListing };

export type KindFilter = 'all' | 'mc_item' | 'rareicon_item' | 'generic';

export const KIND_FILTERS: [KindFilter, string][] = [
	['all', 'All kinds'],
	['mc_item', 'Minecraft'],
	['rareicon_item', 'Rareicon'],
	['generic', 'Other'],
];

const HOUR = 3_600_000;

export function kindOf(ref: Record<string, unknown> | null | undefined): Exclude<KindFilter, 'all'> {
	const k = ref?.['kind'];
	return k === 'mc_item' || k === 'rareicon_item' ? k : 'generic';
}

export const filterRows = (rows: readonly MarketListing[], f: KindFilter) =>
	f === 'all' ? [...rows] : rows.filter((r) => kindOf(r.item_ref) === f);

export function kindCounts(rows: readonly MarketListing[]): Record<KindFilter, number> {
	const n: Record<KindFilter, number> = { all: rows.length, mc_item: 0, rareicon_item: 0, generic: 0 };
	for (const r of rows) n[kindOf(r.item_ref)]++;
	return n;
}

export function browseSummary(rows: readonly MarketListing[], now: number) {
	const left = (r: MarketListing) => Date.parse(r.expires_at) - now;
	return {
		live: rows.length,
		buyNow: rows.filter((r) => r.buy_now_price !== null).length,
		auctions: rows.filter((r) => r.min_bid !== null).length,
		closing: rows.filter((r) => left(r) > 0 && left(r) < HOUR).length,
	};
}

/** The watch list keys an item by kind and id; a ref without both cannot be watched. */
export function watchEntry(ref: Record<string, unknown> | null | undefined): WatchEntry | null {
	const kind = ref?.['kind'];
	const id = ref?.['id'];
	if (typeof kind !== 'string' || !kind) return null;
	if (typeof id !== 'string' && typeof id !== 'number') return null;
	return String(id) ? { kind, ref: String(id) } : null;
}

export function watchStarHtml(e: WatchEntry, on: boolean, size: 'sm' | 'md' = 'md'): string {
	const label = on ? 'Remove from watch list' : 'Add to watch list';
	return `<button type="button" class="kbve-market__watch kbve-market__watch--${size}${on ? ' kbve-market__watch--on' : ''}" data-mkt-watch="${esc(e.kind)}" data-mkt-ref="${esc(e.ref)}" aria-pressed="${on}" aria-label="${label}" title="${label}"><span aria-hidden="true">${on ? '★' : '☆'}</span></button>`;
}

export function enchantsHtml(ref: unknown, compact: boolean): string {
	const list = parseEnchants(ref);
	if (!list.length) return '';
	if (compact)
		return `<span class="kbve-enchant-marker" title="${esc(list.map(formatEnchant).join(', '))}"><span aria-hidden="true">✨</span> <span class="kbve-enchant-marker__count">${list.length}</span><span class="sr-only"> enchantments</span></span>`;
	const chips = list
		.map((e) => {
			const d = enchantDef(e.id);
			const cls = `kbve-enchant-chip${d?.curse ? ' kbve-enchant-chip--curse' : ''}${d?.treasure ? ' kbve-enchant-chip--treasure' : ''}`;
			return `<li class="${cls}">${esc(formatEnchant(e))}</li>`;
		})
		.join('');
	return `<ul class="kbve-enchant-list" aria-label="Enchantments">${chips}</ul>`;
}

const price = (label: string, n: number | null) =>
	`<span class="mkt-price"><span class="mkt-price__label">${label}</span><span class="mkt-price__value">${esc(formatKhash(n))}</span></span>`;

export function pricesHtml(r: Pick<MarketListing, 'buy_now_price' | 'current_bid' | 'min_bid'>): string {
	const buy = r.buy_now_price !== null ? price('Buy now', r.buy_now_price) : '';
	const bid =
		r.current_bid !== null
			? price('Top bid', r.current_bid)
			: r.min_bid !== null
				? price('Opens at', r.min_bid)
				: '';
	return buy + bid;
}

export function cardHtml(r: MarketListing, watched: boolean, now: number): string {
	const c = countdown(r.expires_at, now);
	const urgent = !c.expired && c.totalMs < HOUR;
	const entry = watchEntry(r.item_ref);
	const name = refName(r.item_ref);
	return `<li class="mkt-card"${urgent ? ' data-urgent' : ''}><a class="mkt-card__link" href="${listingHref(r.listing_id)}"><span class="mkt-card__icon">${itemIconHtml(r.item_ref, 72)}</span><span class="mkt-card__name">${esc(name)}${enchantsHtml(r.item_ref, true)}</span><span class="mkt-card__prices">${pricesHtml(r)}</span><time class="mkt-card__left" datetime="${esc(r.expires_at)}">${esc(c.expired ? 'Closed' : `${formatCountdown(c)} left`)}</time></a>${entry ? `<span class="mkt-card__watch">${watchStarHtml(entry, watched, 'sm')}</span>` : ''}</li>`;
}

export const DURATIONS: [string, string, number][] = [
	['24h', '24 hours', 24 * HOUR],
	['3d', '3 days', 3 * 24 * HOUR],
	['7d', '7 days', 7 * 24 * HOUR],
	['14d', '14 days', 14 * 24 * HOUR],
	['30d', '30 days', 30 * 24 * HOUR],
];

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export interface SellInput {
	item: string;
	qty: string;
	buy: string;
	min: string;
	duration: string;
}

export type SellParse =
	| {
			ok: true;
			body: { src_item_id: string; qty: number | null; buy_now_price: number | null; min_bid: number | null; expires_at: string };
	  }
	| { ok: false; error: string };

const whole = (s: string) => {
	const t = s.trim();
	if (!t) return null;
	return wholeAmount(t) || NaN;
};

export function parseSell(v: SellInput, now: number, held?: Item): SellParse {
	const id = v.item.trim();
	if (!UUID_RE.test(id)) return { ok: false, error: 'Pick an item from your inventory.' };
	const buy = whole(v.buy);
	const min = whole(v.min);
	const qty = whole(v.qty);
	if (buy === null && min === null) return { ok: false, error: 'Set a buy-now price, an opening bid, or both.' };
	if (Number.isNaN(buy)) return { ok: false, error: 'The buy-now price must be a whole number of KHash above zero.' };
	if (Number.isNaN(min)) return { ok: false, error: 'The opening bid must be a whole number of KHash above zero.' };
	if (Number.isNaN(qty)) return { ok: false, error: 'Quantity must be a whole number above zero, or blank for the whole stack.' };
	if (qty !== null && held && qty > Math.max(1, held.qty))
		return { ok: false, error: `You hold ${Math.max(1, held.qty).toLocaleString()} of these.` };
	const ms = DURATIONS.find(([k]) => k === v.duration)?.[2] ?? DURATIONS[0][2];
	return {
		ok: true,
		body: { src_item_id: id, qty: qty ?? held?.qty ?? null, buy_now_price: buy, min_bid: min, expires_at: new Date(now + ms).toISOString() },
	};
}

/** Why a listing did not go through, as HTML; `retried` is one whose first try got no answer. */
export function sellRefusalHtml(e: unknown, retried: boolean): string {
	const mine = '<a href="/dashboard/market/">My Marketplace</a>';
	if (!(e instanceof RequestError) || outcomeUnknown(e))
		return `No answer came back, so it is not known whether your listing went through. List the same thing again to find out: it is only ever listed once. Before you change it or leave this page, look in ${mine}.`;
	if (retried && [403, 404, 409].includes(e.status))
		return `The market refused this one, which can mean that your earlier try went through. Look in ${mine}.`;
	if (e.code === 'conflict') return `That item is no longer free to list, so nothing was listed. It may be on the market already; look in ${mine}.`;
	if (e.code === 'invalid_argument')
		return 'The market refused these amounts, so nothing was listed. Check the quantity against what you hold, and that the opening bid is not above the buy-now price.';
	return esc(e.message || 'Listing failed.');
}

/** Only a held row can be listed; one already in escrow is on the market. */
export const sellable = (items: readonly Item[]) =>
	items.filter((i) => i.state === 'held').sort((a, b) => itemName(a).localeCompare(itemName(b)));

export function itemOptionsHtml(items: readonly Item[], selected: string): string {
	const head = `<option value="">${items.length ? 'Choose an item' : 'Nothing to sell'}</option>`;
	return (
		head +
		items
			.map((i) => {
				const label = `${itemName(i)}${i.qty > 1 ? ` × ${i.qty.toLocaleString()}` : ''}`;
				return `<option value="${esc(i.item_id)}"${i.item_id === selected ? ' selected' : ''}>${esc(label)}</option>`;
			})
			.join('')
	);
}
