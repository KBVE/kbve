import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import type { Item } from '../dashboard/inventoryView';
import { get, post, sessionToken } from '../dashboard/sessionFetch';
import type { IdResponse, MarketListing, MarketListingDetail } from './api';
import {
	GetBalanceResponseSchema,
	MarketIdSchema,
	MarketListingDetailSchema,
	MarketListingSchema,
	type MarketCreateListingRequest,
} from '@kbve/proto/wallet-schema';

// The same calls as api.ts, over sessionFetch: api.ts goes through the
// droid and astro barrels, which a plain-DOM page should not load.

export type SellBody = Omit<MarketCreateListingRequest, 'idempotency_key'>;

export interface MarketClient {
	token: () => Promise<string | null>;
	listActive: (limit: number, after?: MarketListing) => Promise<MarketListing[]>;
	listingDetail: (id: number) => Promise<MarketListingDetail>;
	myAccountId: (token: string) => Promise<string | null>;
	myItems: (token: string) => Promise<Item[]>;
	/** The market does a `key` once, so a retry sends the one it sent before. */
	createListing: (token: string, body: SellBody, key: string) => Promise<IdResponse>;
	placeBid: (token: string, id: number, amount: number, key: string) => Promise<IdResponse>;
	buyNow: (token: string, id: number, key: string) => Promise<IdResponse>;
	cancelListing: (token: string, id: number) => Promise<void>;
	walletChanged: () => void;
}

async function publicGet<T>(path: string): Promise<T> {
	const res = await fetch(`${DASH_PROXY_BASE}${path}`, { signal: AbortSignal.timeout(15_000) });
	if (!res.ok) throw new Error(`HTTP ${res.status}`);
	return (await res.json()) as T;
}

/** The wallet card listens on this channel and re-reads the balance. */
export function walletChanged(): void {
	if (typeof BroadcastChannel === 'undefined') return;
	try {
		const ch = new BroadcastChannel('kbve-wallet-sync');
		ch.postMessage({ type: 'refresh' });
		ch.close();
	} catch {
		/* unsupported */
	}
}

const id = (r: unknown): IdResponse => MarketIdSchema.parse(r);

export const marketClient: MarketClient = {
	token: sessionToken,
	listActive: (limit, after) => {
		const q = new URLSearchParams({ limit: String(limit) });
		if (after) {
			q.set('before_created_at', after.created_at);
			q.set('before_id', String(after.listing_id));
		}
		return publicGet<unknown>(`/api/v1/market/listings?${q}`).then((r) => MarketListingSchema.array().parse(r));
	},
	listingDetail: (id) =>
		publicGet<unknown>(`/api/v1/market/listings/${id}`).then((r) => MarketListingDetailSchema.parse(r)),
	myAccountId: async (token) => {
		try {
			const r = await get<unknown>('/api/v1/wallet/me/balance', token);
			return GetBalanceResponseSchema.parse(r).account_id;
		} catch {
			return null;
		}
	},
	myItems: (token) => get<Item[]>('/api/v1/inventory/me/items?limit=100', token),
	createListing: (token, body, idempotency_key) =>
		post<unknown>('/api/v1/market/listings', token, { ...body, idempotency_key }).then(id),
	placeBid: (token, listing, amount, idempotency_key) =>
		post<unknown>(`/api/v1/market/listings/${listing}/bid`, token, { amount, idempotency_key }).then(id),
	buyNow: (token, listing, idempotency_key) =>
		post<unknown>(`/api/v1/market/listings/${listing}/buy-now`, token, { idempotency_key }).then(id),
	cancelListing: (token, id) => post<void>(`/api/v1/market/listings/${id}/cancel`, token, { reason: null }),
	walletChanged,
};
