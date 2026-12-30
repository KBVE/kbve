import { createApiClient } from './client';
import type { ApiClient, ApiClientConfig } from './client';
import type { components } from './schema';
import type { RequestResult } from '../net';
import type {
	GetBalanceResponse,
	LedgerPage,
	LedgerRequest,
	ListCouponsItem,
	MarketBuyNowRequest,
	MarketCancelListingRequest,
	MarketCreateListingRequest,
	MarketId,
	MarketListing,
	MarketListingDetail,
	MarketMyBid,
	MarketMyListing,
	MarketPlaceBidRequest,
	RedeemCouponRequest,
	RedeemCouponResponse,
} from '@kbve/proto/wallet-schema';
import type {
	CommentCreated,
	CreateCommentRequest,
	CreateThreadRequest,
	ForumSpaces,
	ForumTags,
	ThreadCreated,
} from '@kbve/proto/forum-schema';
import type { McPlayerList } from '@kbve/proto/mc_players-schema';
import type {
	Caller,
	OwnerProfile,
	PublicProfile,
	SetUsernameRequest,
	SetUsernameResponse,
	StaffCheck,
} from '@kbve/proto/profile-schema';

export type Schemas = components['schemas'];

type R<T> = Promise<RequestResult<T>>;

export type LedgerQuery = LedgerRequest;

export interface KbveApi {
	client: ApiClient;
	system: {
		health(): R<Schemas['HealthResponse']>;
	};
	profile: {
		me(): R<OwnerProfile>;
		byUsername(username: string): R<PublicProfile>;
		setUsername(body: SetUsernameRequest): R<SetUsernameResponse>;
	};
	wallet: {
		balance(): R<GetBalanceResponse>;
		coupons(): R<ListCouponsItem[]>;
		redeemCoupon(
			body: RedeemCouponRequest,
		): R<RedeemCouponResponse>;
		ledger(query?: LedgerQuery): R<LedgerPage>;
	};
	market: {
		listings(): R<MarketListing[]>;
		listing(id: number): R<MarketListingDetail>;
		myListings(): R<MarketMyListing[]>;
		myBids(): R<MarketMyBid[]>;
		create(body: MarketCreateListingRequest): R<MarketId>;
		bid(
			id: number,
			body: MarketPlaceBidRequest,
		): R<MarketId>;
		buyNow(
			id: number,
			body: MarketBuyNowRequest,
		): R<MarketId>;
		cancel(id: number, body: MarketCancelListingRequest): R<unknown>;
	};
	mc: {
		players(): R<McPlayerList>;
		texture(hash: string): R<unknown>;
	};
	account: {
		me(): R<Caller>;
		staff(): R<StaffCheck>;
	};
	forum: {
		spaces(): R<ForumSpaces>;
		tags(): R<ForumTags>;
		createThread(body: CreateThreadRequest): R<ThreadCreated>;
		createComment(
			slugOrId: string,
			body: CreateCommentRequest,
		): R<CommentCreated>;
	};
	osrs: {
		item(itemId: string): R<unknown>;
	};
}

export function createKbveApi(config: ApiClientConfig): KbveApi {
	const client = createApiClient(config);
	return {
		client,
		system: {
			health: () => client.get('/health') as R<Schemas['HealthResponse']>,
		},
		profile: {
			me: () =>
				client.get('/api/v1/profile/me') as R<OwnerProfile>,
			byUsername: (username) =>
				client.get('/api/v1/profile/{username}', {
					path: { username },
				}) as R<PublicProfile>,
			setUsername: (body) =>
				client.post('/api/v1/profile/username', { body }) as R<
					SetUsernameResponse
				>,
		},
		wallet: {
			balance: () =>
				client.get('/api/v1/wallet/me/balance') as R<
					GetBalanceResponse
				>,
			coupons: () =>
				client.get('/api/v1/wallet/me/coupons') as R<
					ListCouponsItem[]
				>,
			redeemCoupon: (body) =>
				client.post('/api/v1/wallet/me/redeem-coupon', { body }) as R<
					RedeemCouponResponse
				>,
			ledger: (query) =>
				client.get('/api/v1/wallet/me/ledger', {
					query: query as never,
				}) as R<LedgerPage>,
		},
		market: {
			listings: () =>
				client.get('/api/v1/market/listings') as R<
					MarketListing[]
				>,
			listing: (id) =>
				client.get('/api/v1/market/listings/{listing_id}', {
					path: { listing_id: id },
				}) as R<MarketListingDetail>,
			myListings: () =>
				client.get('/api/v1/market/me/listings') as R<
					MarketMyListing[]
				>,
			myBids: () =>
				client.get('/api/v1/market/me/bids') as R<
					MarketMyBid[]
				>,
			create: (body) =>
				client.post('/api/v1/market/listings', { body }) as R<
					MarketId
				>,
			bid: (id, body) =>
				client.post('/api/v1/market/listings/{listing_id}/bid', {
					path: { listing_id: id },
					body,
				}) as R<MarketId>,
			buyNow: (id, body) =>
				client.post('/api/v1/market/listings/{listing_id}/buy-now', {
					path: { listing_id: id },
					body,
				}) as R<MarketId>,
			cancel: (id, body) =>
				client.post('/api/v1/market/listings/{listing_id}/cancel', {
					path: { listing_id: id },
					body,
				}),
		},
		mc: {
			players: () => client.get('/api/v1/mc/players') as R<McPlayerList>,
			texture: (hash) =>
				client.get('/api/v1/mc/textures/{hash}', { path: { hash } }),
		},
		account: {
			me: () => client.get('/api/v1/me') as R<Caller>,
			staff: () => client.get('/api/v1/me/staff') as R<StaffCheck>,
		},
		forum: {
			spaces: () =>
				client.get('/api/v1/forum/spaces') as R<ForumSpaces>,
			tags: () =>
				client.get('/api/v1/forum/tags') as R<ForumTags>,
			createThread: (body) =>
				client.post('/api/v1/forum/threads', { body }) as R<
					ThreadCreated
				>,
			createComment: (slugOrId, body) =>
				client.post('/api/v1/forum/t/{slug_or_id}/comments', {
					path: { slug_or_id: slugOrId },
					body,
				}) as R<CommentCreated>,
		},
		osrs: {
			item: (itemId) =>
				client.get('/api/v1/osrs/{item_id}', {
					path: { item_id: itemId },
				}),
		},
	};
}
