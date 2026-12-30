import {
	apiFetch as baseApiFetch,
	authedApiFetch,
	ApiError,
} from '@/lib/apiFetch';
import {
	StoreEntitlementSchema,
	StoreIdSchema,
	StoreItemSchema,
	StoreOrderIdSchema,
	StoreOrderSchema,
	StorePriceChangedSchema,
	StorePodSubmissionSchema,
	StoreProductDetailSchema,
	StoreProductSchema,
	StoreStaffOrderSchema,
	TopupCheckoutResponseSchema,
	type FulfillmentValue,
	type OrderStatusValue,
	type StoreAdvanceOrderRequest,
	type StoreBuyPhysicalRequest,
	type StoreBuyRequest,
	type StoreEntitlement,
	type StoreId,
	type StoreItem,
	type StoreOrder,
	type StoreOrderId,
	type StorePodSubmission,
	type StorePriceChanged,
	type StoreProduct,
	type StoreProductDetail,
	type StoreStaffOrder,
	type StoreUpsertProductRequest,
	type StoreUpsertVariantRequest,
	type TopupCheckoutRequest,
	type TopupCheckoutResponse,
} from '@kbve/proto/wallet-schema';

export type {
	ShippingAddress,
	StoreEntitlement,
	StoreItem,
	StorePriceChanged,
	StoreProduct,
	StoreProductDetail,
	StoreVariant,
	Tracking,
} from '@kbve/proto/wallet-schema';
export type Fulfillment = FulfillmentValue;
export type OrderStatus = OrderStatusValue;
export type MyStoreOrder = StoreOrder;
export type StoreOrderStaff = StoreStaffOrder;
export type StaffProductBody = StoreUpsertProductRequest;
export type StaffVariantBody = StoreUpsertVariantRequest;

export class StoreApiError extends ApiError {}

function asStoreError(e: unknown): StoreApiError {
	if (e instanceof StoreApiError) return e;
	if (e instanceof ApiError)
		return new StoreApiError(e.message, e.status, e.code, e.body);
	return new StoreApiError(
		e instanceof Error ? e.message : 'request failed',
		0,
	);
}

/** What a buy refused over its price costs now, or null for any other failure. */
export function priceChanged(e: unknown): StorePriceChanged | null {
	const { code, body } = (e ?? {}) as { code?: unknown; body?: unknown };
	if (code !== 'price_changed') return null;
	return StorePriceChangedSchema.safeParse(body).data ?? null;
}

export function catalog(): Promise<StoreProduct[]> {
	return baseApiFetch<unknown>('/api/v1/store/products')
		.then((rows) => StoreProductSchema.array().parse(rows))
		.catch((e) => {
			throw asStoreError(e);
		});
}

export function myEntitlements(): Promise<StoreEntitlement[]> {
	return authedApiFetch<unknown>('/api/v1/store/me/entitlements')
		.then((rows) => StoreEntitlementSchema.array().parse(rows))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function buyProduct(
	slug: string,
	body: StoreBuyRequest,
): Promise<StoreItem> {
	return authedApiFetch<unknown>(
		`/api/v1/store/products/${encodeURIComponent(slug)}/buy`,
		{ method: 'POST', body: JSON.stringify(body) },
	)
		.then((r) => StoreItemSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function productDetail(slug: string): Promise<StoreProductDetail> {
	return baseApiFetch<unknown>(
		`/api/v1/store/products/${encodeURIComponent(slug)}`,
	)
		.then((d) => StoreProductDetailSchema.parse(d))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffUpsertProduct(
	body: StaffProductBody,
): Promise<StoreId> {
	return authedApiFetch<unknown>('/api/v1/store/staff/products', {
		method: 'POST',
		body: JSON.stringify(body),
	})
		.then((r) => StoreIdSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffSetProductStatus(
	productId: string,
	status: string,
): Promise<void> {
	return authedApiFetch<void>(
		`/api/v1/store/staff/products/${productId}/status`,
		{ method: 'POST', body: JSON.stringify({ status }) },
	).catch((e) => {
		throw asStoreError(e);
	});
}

export function staffUpsertVariant(
	productId: string,
	body: StaffVariantBody,
): Promise<StoreId> {
	return authedApiFetch<unknown>(
		`/api/v1/store/staff/products/${productId}/variants`,
		{ method: 'POST', body: JSON.stringify(body) },
	)
		.then((r) => StoreIdSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffSetVariantStatus(
	variantId: string,
	status: string,
): Promise<void> {
	return authedApiFetch<void>(
		`/api/v1/store/staff/variants/${variantId}/status`,
		{ method: 'POST', body: JSON.stringify({ status }) },
	).catch((e) => {
		throw asStoreError(e);
	});
}

export function buyPhysical(
	variantId: string,
	body: StoreBuyPhysicalRequest,
): Promise<StoreOrderId> {
	return authedApiFetch<unknown>(
		`/api/v1/store/variants/${variantId}/buy`,
		{ method: 'POST', body: JSON.stringify(body) },
	)
		.then((r) => StoreOrderIdSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function myOrders(): Promise<MyStoreOrder[]> {
	return authedApiFetch<unknown>('/api/v1/store/me/orders')
		.then((rows) => StoreOrderSchema.array().parse(rows))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffListOrders(status?: OrderStatus): Promise<StoreOrderStaff[]> {
	const q = status ? `?status=${status}` : '';
	return authedApiFetch<unknown>(`/api/v1/store/staff/orders${q}`)
		.then((rows) => StoreStaffOrderSchema.array().parse(rows))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffAdvanceOrder(
	orderId: number,
	body: StoreAdvanceOrderRequest,
): Promise<void> {
	return authedApiFetch<void>(
		`/api/v1/store/staff/orders/${orderId}/advance`,
		{ method: 'POST', body: JSON.stringify(body) },
	).catch((e) => {
		throw asStoreError(e);
	});
}

export function staffRefundOrder(
	orderId: number,
	reason?: string,
): Promise<void> {
	return authedApiFetch<void>(
		`/api/v1/store/staff/orders/${orderId}/refund`,
		{ method: 'POST', body: JSON.stringify({ reason }) },
	).catch((e) => {
		throw asStoreError(e);
	});
}

export type CreditPack = { pack_id: string; credits: number; label: string };

export const CREDIT_PACKS: CreditPack[] = [
	{ pack_id: 'small', credits: 100, label: '100 credits · $1' },
	{ pack_id: 'medium', credits: 550, label: '550 credits · $5' },
	{ pack_id: 'large', credits: 1200, label: '1200 credits · $10' },
];

export function topupCheckout(packId: string): Promise<TopupCheckoutResponse> {
	const body: TopupCheckoutRequest = { pack_id: packId };
	return authedApiFetch<unknown>('/api/v1/wallet/topup/checkout', {
		method: 'POST',
		body: JSON.stringify(body),
	})
		.then((r) => TopupCheckoutResponseSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}

export function staffSubmitPod(
	orderId: number,
): Promise<StorePodSubmission> {
	return authedApiFetch<unknown>(
		`/api/v1/store/staff/orders/${orderId}/submit-pod`,
		{ method: 'POST' },
	)
		.then((r) => StorePodSubmissionSchema.parse(r))
		.catch((e) => {
		throw asStoreError(e);
	});
}
