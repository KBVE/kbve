import { itemName, kindLabel } from '../dashboard/inventoryView';
import type { MarketListingDetail, MyBid, MyListing } from './api';
import { formatExpiry, formatKhash, formatRelative } from './format';
import type { WatchEntry } from './watchlist';
import { esc } from '../dashboard/html';

export type { MyBid, MyListing, WatchEntry };

/** The part of a listing's public detail a bid row needs. */
export type ListingBrief = Pick<
	MarketListingDetail,
	'item_ref' | 'listing_status' | 'expires_at' | 'current_bid'
>;

export type ListingFilter = 'live' | 'past';
export type BidFilter = 'leading' | 'won' | 'all';

type Tone = 'ok' | 'warn' | 'crit' | 'info';

export const listingHref = (id: number) => `/market/listing/?id=${id}`;

// A listing's item_ref is { kind, id, qty, nbt }; the inventory row it came
// from had the same fields under `ref`, so it names itself the same way.
export function refName(ref: Record<string, unknown> | null | undefined): string {
	const r = ref ?? {};
	const id = typeof r['id'] === 'string' || typeof r['id'] === 'number' ? String(r['id']) : '';
	if (!id) return 'Unknown item';
	const nbt = r['nbt'] && typeof r['nbt'] === 'object' ? (r['nbt'] as Record<string, unknown>) : null;
	return itemName({ ref: id, nbt });
}

export function refQty(ref: Record<string, unknown> | null | undefined): number {
	const q = Number(ref?.['qty']);
	return Number.isFinite(q) && q > 0 ? q : 1;
}

const LISTING: Record<string, [string, Tone]> = {
	active: ['Live', 'ok'],
	sold: ['Sold', 'info'],
	expired: ['Expired', 'warn'],
	cancelled: ['Cancelled', 'crit'],
};

const BID: Record<string, [string, Tone]> = {
	active: ['Leading', 'ok'],
	won: ['Won', 'info'],
	outbid: ['Outbid', 'warn'],
	refunded: ['Refunded', 'crit'],
	cancelled: ['Cancelled', 'crit'],
};

export const listingStatus = (s: string): [string, Tone] => LISTING[s] ?? [s, 'info'];
export const bidStatus = (s: string): [string, Tone] => BID[s] ?? [s, 'info'];

const time = (iso: string | null | undefined) => {
	const t = iso ? Date.parse(iso) : NaN;
	return Number.isFinite(t) ? t : 0;
};

export function summary(
	listings: readonly MyListing[],
	bids: readonly MyBid[],
	watching: number,
) {
	const live = listings.filter((l) => l.listing_status === 'active').length;
	const sold = listings.filter((l) => l.listing_status === 'sold').length;
	const leadingBids = bids.filter((b) => b.bid_status === 'active');
	return {
		live,
		sold,
		leading: leadingBids.length,
		escrow: leadingBids.reduce((n, b) => n + b.amount, 0),
		won: bids.filter((b) => b.bid_status === 'won').length,
		outbid: bids.filter((b) => b.bid_status === 'outbid').length,
		watching,
	};
}

export const filterListings = (rows: readonly MyListing[], f: ListingFilter) =>
	rows
		.filter((l) => (f === 'live') === (l.listing_status === 'active'))
		.sort((a, b) =>
			f === 'live'
				? time(a.expires_at) - time(b.expires_at)
				: time(b.settled_at ?? b.expires_at) - time(a.settled_at ?? a.expires_at),
		);

export const filterBids = (rows: readonly MyBid[], f: BidFilter) =>
	rows
		.filter((b) =>
			f === 'all' ? true : f === 'leading' ? b.bid_status === 'active' : b.bid_status === 'won',
		)
		.sort((a, b) => time(b.placed_at) - time(a.placed_at));

export interface Ending {
	id: number;
	name: string;
	what: string;
	expires_at: string;
}

/** Live listings and leading bids, the soonest to close first. */
export function endingSoonest(
	listings: readonly MyListing[],
	bids: readonly MyBid[],
	briefs: Readonly<Record<number, ListingBrief>>,
	now: number,
	n = 3,
): Ending[] {
	const out: Ending[] = [];
	for (const l of listings)
		if (l.listing_status === 'active' && time(l.expires_at) > now)
			out.push({ id: l.listing_id, name: refName(l.item_ref), what: 'Your listing', expires_at: l.expires_at });
	for (const b of bids) {
		const d = briefs[b.listing_id];
		if (b.bid_status !== 'active' || !d || time(d.expires_at) <= now) continue;
		out.push({ id: b.listing_id, name: refName(d.item_ref), what: `Your bid, ${formatKhash(b.amount)}`, expires_at: d.expires_at });
	}
	return out.sort((a, b) => time(a.expires_at) - time(b.expires_at)).slice(0, n);
}

export const endingHtml = (e: Ending) =>
	`<li class="mk-end"><a class="mk-end__name" href="${listingHref(e.id)}">${esc(e.name)}</a><span class="mk-end__what">${esc(e.what)}</span><time class="mk-end__left" datetime="${esc(e.expires_at)}">${esc(formatExpiry(e.expires_at))}</time></li>`;

const pill = ([label, tone]: [string, Tone]) => `<span class="bd-pill" data-tone="${tone}">${esc(label)}</span>`;

const prices = (l: MyListing) =>
	[
		l.buy_now_price !== null ? `Buy now ${formatKhash(l.buy_now_price)}` : '',
		l.current_bid !== null
			? `Top bid ${formatKhash(l.current_bid)}`
			: l.min_bid !== null
				? `Opens at ${formatKhash(l.min_bid)}`
				: '',
	]
		.filter(Boolean)
		.join(', ');

export function listingRowHtml(l: MyListing): string {
	const qty = refQty(l.item_ref);
	const kind = typeof l.item_ref?.['kind'] === 'string' ? kindLabel(l.item_ref['kind'] as string) : '';
	const meta = [kind, qty > 1 ? `${qty} in the stack` : '', `listing ${l.listing_id}`].filter(Boolean).join(', ');
	const live = l.listing_status === 'active';
	const when = live
		? formatExpiry(l.expires_at)
		: l.settled_at
			? formatRelative(l.settled_at)
			: formatRelative(l.expires_at);
	return `<li class="mk-row"><div class="mk-row__main"><a class="mk-row__title" href="${listingHref(l.listing_id)}">${esc(refName(l.item_ref))}</a><span class="mk-row__meta">${esc(meta)}</span><span class="mk-row__price">${esc(prices(l))}</span></div>${pill(listingStatus(l.listing_status))}<time class="mk-row__when" datetime="${esc(live ? l.expires_at : (l.settled_at ?? l.expires_at))}">${esc(when)}</time></li>`;
}

export function bidRowHtml(b: MyBid, brief: ListingBrief | undefined): string {
	const name = brief ? refName(brief.item_ref) : `Listing ${b.listing_id}`;
	const top =
		brief && b.bid_status === 'outbid' && brief.listing_status === 'active' && brief.current_bid !== null
			? `, top bid now ${formatKhash(brief.current_bid)}`
			: '';
	const ends =
		brief && b.bid_status === 'active' && brief.listing_status === 'active'
			? `<span class="mk-row__meta">Closes ${esc(formatExpiry(brief.expires_at))}</span>`
			: '';
	return `<li class="mk-row"><div class="mk-row__main"><a class="mk-row__title" href="${listingHref(b.listing_id)}">${esc(name)}</a><span class="mk-row__price">${esc(`You bid ${formatKhash(b.amount)}${top}`)}</span>${ends}</div>${pill(bidStatus(b.bid_status))}<time class="mk-row__when" datetime="${esc(b.placed_at)}">${esc(formatRelative(b.placed_at))}</time></li>`;
}

// Only Minecraft items can be watched today, and their page slug is the ref
// with dashes.
export function watchHref(e: WatchEntry): string | null {
	return e.kind === 'mc_item' ? `/mc/items/${e.ref.replace(/_/g, '-')}/` : null;
}

export function watchRowHtml(e: WatchEntry): string {
	const name = refName({ kind: e.kind, id: e.ref });
	const href = watchHref(e);
	const title = href
		? `<a class="mk-row__title" href="${esc(href)}">${esc(name)}</a>`
		: `<span class="mk-row__title">${esc(name)}</span>`;
	return `<li class="mk-row" data-watch><div class="mk-row__main">${title}<span class="mk-row__meta">${esc(kindLabel(e.kind))}</span></div><button type="button" class="bd-btn" data-mk-unwatch="${esc(e.kind)}" data-mk-ref="${esc(e.ref)}" aria-label="${esc(`Stop watching ${name}`)}">Unwatch</button></li>`;
}
