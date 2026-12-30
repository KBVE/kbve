import {
	MarketIdSchema,
	MarketMyListingSchema,
	type MarketCreateListingRequest,
	type MarketCancelListingRequest,
} from '@kbve/proto/wallet-schema';
import { authBridge } from '../authBridge';

/** The kbve.com market: a name is sold there, through its escrow, for KHash. */
const KBVE = 'https://kbve.com';

export const MARKET = `${KBVE}/market/`;

export function marketListingUrl(id: number): string {
	return `${KBVE}/market/listing/?id=${id}`;
}

export interface Sale {
	listing_id: number;
	buy_now_price: number | null;
	expires_at: string;
}

type Result = { ok: true; id?: number } | { ok: false; message: string };

async function send(
	method: string,
	path: string,
	body?: unknown,
): Promise<{ status: number; data: unknown } | null> {
	const session = await authBridge.getSession().catch(() => null);
	if (!session?.access_token) return null;
	const res = await fetch(`${KBVE}${path}`, {
		method,
		headers: {
			Authorization: `Bearer ${session.access_token}`,
			...(body === undefined
				? {}
				: { 'Content-Type': 'application/json' }),
		},
		body: body === undefined ? undefined : JSON.stringify(body),
	}).catch(() => null);
	if (!res) return { status: 0, data: null };
	return { status: res.status, data: await res.json().catch(() => null) };
}

/** The market's own words, made readable where they are a code. */
function refusal(data: unknown): string {
	const text = String(
		(data as { message?: string; error?: string } | null)?.message ??
			(data as { error?: string } | null)?.error ??
			'',
	);
	if (/mfa_required/.test(text))
		return 'Your account asks for two-factor sign-in before listing. Sign in with it on kbve.com and list the name there.';
	if (/insufficient|funds/i.test(text)) return 'Not enough KHash.';
	return text || 'The market did not take it. Try again.';
}

/** Active sales of names, by name. */
export async function myNameSales(): Promise<Map<string, Sale>> {
	const res = await send('GET', '/api/v1/market/me/listings?limit=100');
	const sales = new Map<string, Sale>();
	if (!res || res.status !== 200) return sales;
	const rows = MarketMyListingSchema.array().safeParse(res.data);
	if (!rows.success) return sales;
	for (const row of rows.data) {
		if (
			row.listing_status === 'active' &&
			row.item_ref.kind === 'discordsh_vanity'
		) {
			sales.set(row.item_ref.id, {
				listing_id: row.listing_id,
				buy_now_price: row.buy_now_price,
				expires_at: row.expires_at,
			});
		}
	}
	return sales;
}

export async function sellName(
	itemId: string,
	price: number,
	days: number,
): Promise<Result> {
	const body: MarketCreateListingRequest = {
		src_item_id: itemId,
		qty: 1,
		buy_now_price: price,
		min_bid: null,
		expires_at: new Date(Date.now() + days * 86_400_000).toISOString(),
		idempotency_key: crypto.randomUUID(),
	};
	const res = await send('POST', '/api/v1/market/listings', body);
	if (!res) return { ok: false, message: 'Sign in to sell.' };
	if (res.status >= 200 && res.status < 300)
		return { ok: true, id: MarketIdSchema.safeParse(res.data).data?.id };
	return { ok: false, message: refusal(res.data) };
}

export async function unsellName(listingId: number): Promise<Result> {
	const body: MarketCancelListingRequest = {
		reason: 'taken off the market from discord.sh',
	};
	const res = await send(
		'POST',
		`/api/v1/market/listings/${listingId}/cancel`,
		body,
	);
	if (!res) return { ok: false, message: 'Sign in first.' };
	if (res.status >= 200 && res.status < 300) return { ok: true };
	return { ok: false, message: refusal(res.data) };
}
