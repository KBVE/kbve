import { esc } from '../dashboard/html';
import { kindLabel } from '../dashboard/inventoryView';
import type { MarketListingDetail } from './api';
import type { ListingBid } from '@kbve/proto/wallet-schema';
import { countdown, formatCountdown } from './countdown';
import { formatKhash, formatRelative, wholeAmount } from './format';
import { itemIconHtml } from './itemIcon';
import { enchantsHtml, watchEntry, watchStarHtml } from './marketBrowseView';
import { bidStatus, listingStatus, refName, refQty } from './marketProfileView';
import { RequestError } from '../dashboard/sessionFetch';
import { outcomeUnknown } from './sendOnce';

export type { MarketListingDetail };

export function readId(search: string): number | null {
	const raw = new URLSearchParams(search).get('id');
	const n = Number(raw);
	return raw && Number.isInteger(n) && n > 0 ? n : null;
}

export interface Can {
	active: boolean;
	seller: boolean;
	buy: boolean;
	bid: boolean;
	cancel: boolean;
	signIn: boolean;
	nextBid: number;
}

export function nextBid(row: Pick<MarketListingDetail, 'current_bid' | 'min_bid'>): number {
	return row.current_bid !== null ? row.current_bid + 1 : (row.min_bid ?? 1);
}

export function can(row: MarketListingDetail, authed: boolean, me: string | null, now: number): Can {
	const active = row.listing_status === 'active' && !countdown(row.expires_at, now).expired;
	const seller = Boolean(me && row.seller_account === me);
	const buyer = active && authed && !seller;
	return {
		active,
		seller,
		buy: buyer && row.buy_now_price !== null,
		bid: buyer && row.min_bid !== null,
		cancel: active && authed && seller,
		signIn: active && !authed,
		nextBid: nextBid(row),
	};
}

export type BidParse = { ok: true; amount: number } | { ok: false; error: string };

/** `retry` holds the bids no answer came back for: one may be the top bid itself, so it is not held to the minimum. */
export function parseBid(input: string, row: Pick<MarketListingDetail, 'current_bid' | 'min_bid' | 'buy_now_price'>, retry?: (amount: number) => boolean): BidParse {
	const n = wholeAmount(input);
	const min = nextBid(row);
	if (!n) return { ok: false, error: 'A bid is a whole number of KHash above zero.' };
	if (n < min && !retry?.(n)) return { ok: false, error: `Bid at least ${formatKhash(min)}.` };
	if (row.buy_now_price !== null && n > row.buy_now_price) return { ok: false, error: `Buy now costs ${formatKhash(row.buy_now_price)}, so a bid cannot be above it.` };
	return { ok: true, amount: n };
}

export type MarketStep = 'buy' | 'bid' | 'cancel';

export function placedText(row: MarketListingDetail, bid: number, amount: number): string {
	const sum = formatKhash(amount);
	switch (row.bids.find((b) => b.bid_id === bid)?.status) {
		case 'active':
			return `You lead at ${sum}. It stays held until you are outbid or the auction closes.`;
		case 'won':
			return `Your bid of ${sum} won this listing.`;
		case 'outbid':
			return `Your bid of ${sum} was placed and has since been outbid, so its KHash is back in your wallet.`;
		case 'refunded':
		case 'cancelled':
			return `Your bid of ${sum} was placed, but the listing closed and its KHash is back in your wallet.`;
	}
	return `Your bid of ${sum} was placed. It stays held until you are outbid or the auction closes.`;
}

/** Why a step did not go through; `retried` is one whose first try got no answer. */
export function marketRefusal(e: unknown, step: MarketStep, amount: number | null, retried: boolean): string {
	const sum = formatKhash(amount);
	if (!(e instanceof RequestError) || outcomeUnknown(e)) {
		const head = 'No answer came back, so it is not known whether';
		if (step === 'buy')
			return `${head} your purchase went through. Look under your bids in My Marketplace before you try again; a repeat is never done twice.`;
		if (step === 'bid')
			return `${head} your bid of ${sum} went through. Place the same bid again to find out: it is only ever placed once. Before you bid another amount, look under your bids in My Marketplace.`;
		return `${head} your cancellation went through. Check the listing before you try again; a repeat is never done twice.`;
	}
	if (retried && [403, 404, 409].includes(e.status))
		return `The market refused this one, which can mean that your earlier try went through. ${step === 'cancel' ? 'Check the listing.' : 'Look under your bids in My Marketplace.'}`;
	if (e.code === 'insufficient_funds') return `Your wallet does not hold ${sum}, so nothing was sent.`;
	if (e.code === 'conflict') return 'The listing changed after you opened it, so nothing was done. Check it again.';
	return e.message || 'That did not go through.';
}

export function heroHtml(row: MarketListingDetail, watched: boolean): string {
	const entry = watchEntry(row.item_ref);
	const kind = typeof row.item_ref?.['kind'] === 'string' ? kindLabel(row.item_ref['kind'] as string) : '';
	const qty = refQty(row.item_ref);
	const [label, tone] = listingStatus(row.listing_status);
	const meta = [kind, qty > 1 ? `${qty.toLocaleString()} in the stack` : '', `listing ${row.listing_id}`].filter(Boolean).join(', ');
	return `<div class="mkt-item"><span class="mkt-item__icon">${itemIconHtml(row.item_ref, 112)}</span><div class="mkt-item__body"><h1 class="bento-title mkt-item__title" id="mkt-title">${esc(refName(row.item_ref))}</h1><p class="mkt-item__meta">${esc(meta)}</p><div class="mkt-item__tags"><span class="bd-pill" data-tone="${tone}">${esc(label)}</span>${entry ? watchStarHtml(entry, watched) : ''}</div>${enchantsHtml(row.item_ref, false)}<p class="mkt-item__who">Sold by <code>${esc(row.seller_account)}</code>, listed ${esc(formatRelative(row.created_at))}</p></div></div>`;
}

export function closesText(row: MarketListingDetail, now: number): { big: string; small: string } {
	const c = countdown(row.expires_at, now);
	if (row.listing_status === 'active' && !c.expired)
		return { big: formatCountdown(c), small: `Closes ${new Date(row.expires_at).toLocaleString()}` };
	const [label] = listingStatus(row.listing_status === 'active' ? 'expired' : row.listing_status);
	return { big: label, small: row.settled_at ? `Settled ${formatRelative(row.settled_at)}` : `Closed ${formatRelative(row.expires_at)}` };
}

export type BidRow = Pick<ListingBid, 'amount' | 'status' | 'placed_at'>;

export function bidRows(row: MarketListingDetail): BidRow[] {
	return row.bids
		.map(({ amount, status, placed_at }) => ({ amount, status, placed_at }))
		.sort((a, b) => Date.parse(b.placed_at) - Date.parse(a.placed_at))
		.slice(0, 25);
}

export function bidHistoryHtml(b: BidRow): string {
	const [label, tone] = bidStatus(b.status);
	const when = b.placed_at
		? `<time class="mk-row__when" datetime="${esc(b.placed_at)}">${esc(formatRelative(b.placed_at))}</time>`
		: '<span class="mk-row__when">—</span>';
	return `<li class="mk-row"><div class="mk-row__main"><span class="mk-row__title">${esc(formatKhash(b.amount))}</span></div><span class="bd-pill" data-tone="${tone}">${esc(label)}</span>${when}</li>`;
}
