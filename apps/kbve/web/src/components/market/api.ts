import {
	apiFetch as baseApiFetch,
	authedApiFetch,
	ApiError,
} from '@/lib/apiFetch';
import {
	MarketIdSchema,
	MarketListingDetailSchema,
	MarketListingSchema,
	MarketMyBidSchema,
	MarketMyListingSchema,
	type MarketBidsRequest,
	type MarketBuyNowRequest,
	type MarketCancelListingRequest,
	type MarketCreateListingRequest,
	type MarketId,
	type MarketListing,
	type MarketListingDetail,
	type MarketListingsRequest,
	type MarketMyBid,
	type MarketMyListing,
	type MarketPlaceBidRequest,
} from '@kbve/proto/wallet-schema';

export type {
	MarketListing,
	MarketListingDetail,
} from '@kbve/proto/wallet-schema';
export type MyListing = MarketMyListing;
export type MyBid = MarketMyBid;
export type IdResponse = MarketId;

export class MarketApiError extends ApiError {}

function asMarketError(e: unknown): MarketApiError {
	if (e instanceof MarketApiError) return e;
	if (e instanceof ApiError)
		return new MarketApiError(e.message, e.status, e.code);
	return new MarketApiError(
		e instanceof Error ? e.message : 'request failed',
		0,
	);
}

async function publicGet<T>(path: string): Promise<T> {
	try {
		return await baseApiFetch<T>(path);
	} catch (e) {
		throw asMarketError(e);
	}
}

async function authedFetch<T>(
	path: string,
	init: RequestInit = {},
): Promise<T> {
	try {
		return await authedApiFetch<T>(path, init);
	} catch (e) {
		throw asMarketError(e);
	}
}

function buildQuery(
	params: Record<string, string | number | null | undefined>,
): string {
	const usp = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) {
		if (v === null || v === undefined || v === '') continue;
		usp.set(k, String(v));
	}
	const s = usp.toString();
	return s ? `?${s}` : '';
}

export async function listActive(
	c: MarketListingsRequest = {},
): Promise<MarketListing[]> {
	const rows = await publicGet<unknown>(
		`/api/v1/market/listings${buildQuery({
			limit: c.limit ?? 25,
			before_created_at: c.before_created_at,
			before_id: c.before_id,
		})}`,
	);
	return MarketListingSchema.array().parse(rows);
}

export async function listingDetail(id: number): Promise<MarketListingDetail> {
	return MarketListingDetailSchema.parse(
		await publicGet<unknown>(`/api/v1/market/listings/${id}`),
	);
}

export async function myListings(
	c: MarketListingsRequest = {},
): Promise<MyListing[]> {
	const rows = await authedFetch<unknown>(
		`/api/v1/market/me/listings${buildQuery({
			limit: c.limit ?? 25,
			before_created_at: c.before_created_at,
			before_id: c.before_id,
		})}`,
	);
	return MarketMyListingSchema.array().parse(rows);
}

export async function myBids(c: MarketBidsRequest = {}): Promise<MyBid[]> {
	const rows = await authedFetch<unknown>(
		`/api/v1/market/me/bids${buildQuery({
			limit: c.limit ?? 25,
			before_placed_at: c.before_placed_at,
			before_id: c.before_id,
		})}`,
	);
	return MarketMyBidSchema.array().parse(rows);
}

export async function createListing(
	body: MarketCreateListingRequest,
): Promise<IdResponse> {
	return MarketIdSchema.parse(
		await authedFetch<unknown>('/api/v1/market/listings', {
			method: 'POST',
			body: JSON.stringify(body),
		}),
	);
}

export async function placeBid(
	listingId: number,
	body: MarketPlaceBidRequest,
): Promise<IdResponse> {
	return MarketIdSchema.parse(
		await authedFetch<unknown>(`/api/v1/market/listings/${listingId}/bid`, {
			method: 'POST',
			body: JSON.stringify(body),
		}),
	);
}

export async function buyNow(
	listingId: number,
	body: MarketBuyNowRequest,
): Promise<IdResponse> {
	return MarketIdSchema.parse(
		await authedFetch<unknown>(
			`/api/v1/market/listings/${listingId}/buy-now`,
			{
				method: 'POST',
				body: JSON.stringify(body),
			},
		),
	);
}

export function cancelListing(
	listingId: number,
	body: MarketCancelListingRequest,
): Promise<void> {
	return authedFetch<void>(`/api/v1/market/listings/${listingId}/cancel`, {
		method: 'POST',
		body: JSON.stringify(body),
	});
}
