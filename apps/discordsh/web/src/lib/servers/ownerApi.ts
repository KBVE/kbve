import { heldKeys, outcomeUnknown } from '@kbve/droid/held-keys';
import { authBridge } from '../authBridge';
import type { MyListing } from './discordshEdge';
import type { ListingDetail } from './types';

export { LANGUAGES, REPORT_REASONS } from './types';
export type { ListingDetail };

const BALLOT = '/api/v1/ballot';

/** A route ballot has but the database does not yet: 503 until the migration. */
export type Unavailable = 'unavailable';

export interface Reply {
	success: boolean;
	message?: string;
	/** No answer was seen, so it may have been carried out. */
	unknown?: boolean;
}

interface Answer<T> {
	status: number;
	data: T | null;
}

async function call<T>(
	method: string,
	path: string,
	body?: unknown,
): Promise<Answer<T> | 'anon'> {
	const session = await authBridge.getSession().catch(() => null);
	if (!session?.access_token) return 'anon';
	const headers: Record<string, string> = {
		Authorization: `Bearer ${session.access_token}`,
	};
	if (body !== undefined) headers['Content-Type'] = 'application/json';
	const res = await fetch(`${BALLOT}${path}`, {
		method,
		headers,
		body: body === undefined ? undefined : JSON.stringify(body),
	}).catch(() => null);
	if (!res) return { status: 0, data: null };
	const data = (await res.json().catch(() => null)) as T | null;
	return { status: res.status, data };
}

// A refusal is 400 with the function's row; anything else carries `error`.
async function write(
	method: string,
	path: string,
	body?: unknown,
): Promise<Reply & { unavailable?: boolean; price_changed?: RentNow | null }> {
	const res = await call<
		Reply & { error?: string; price_changed?: RentNow | null }
	>(method, path, body);
	if (res === 'anon') {
		return {
			success: false,
			message: 'Not authenticated. Please sign in.',
		};
	}
	if (res.status === 503) {
		return {
			success: false,
			unavailable: true,
			// Ballot's own 503 names its error and did nothing; a proxy's says nothing of ballot.
			unknown: typeof res.data?.error !== 'string',
			message: 'Not available yet.',
		};
	}
	const ok = res.status >= 200 && res.status < 300;
	return {
		success: ok && res.data?.success !== false,
		unknown: outcomeUnknown(res),
		price_changed: res.data?.price_changed,
		message:
			res.data?.message ??
			res.data?.error ??
			(ok ? undefined : 'Something went wrong. Try again.'),
	};
}

const id = encodeURIComponent;

// ── /me ─────────────────────────────────────────────────────────────

/** `language` and `invite_dead` are absent until the directory migration. */
export interface OwnedListing extends MyListing {
	language?: string | null;
	invite_dead?: boolean;
}

export interface Me {
	listings: OwnedListing[];
	staff: boolean;
}

export async function loadMe(): Promise<Me | 'anon' | Unavailable> {
	const res = await call<{ listings: OwnedListing[]; staff?: boolean }>(
		'GET',
		'/me',
	);
	if (res === 'anon' || res.status === 401) return 'anon';
	if (res.status !== 200 || !res.data) return 'unavailable';
	return { listings: res.data.listings, staff: res.data.staff === true };
}

export function listingHref(l: { slug?: string | null; listing_id: string }) {
	return `/s/${id(l.slug || l.listing_id)}/`;
}

// ── Language ────────────────────────────────────────────────────────

export function setLanguage(listingId: string, language: string | null) {
	return write('PUT', `/listings/${id(listingId)}/language`, { language });
}

// ── Stats ───────────────────────────────────────────────────────────

export interface StatsDay {
	day: string;
	views: number;
	joins: number;
	votes: number;
	bumps: number;
}

export async function listingStats(
	listingId: string,
	days = 30,
): Promise<StatsDay[] | Unavailable> {
	const res = await call<{ days: StatsDay[] }>(
		'GET',
		`/listings/${id(listingId)}/stats?days=${days}`,
	);
	if (res === 'anon' || res.status !== 200 || !res.data) return 'unavailable';
	return res.data.days;
}

/** The function returns only days with activity; the chart wants every day. */
export function fillDays(rows: StatsDay[], days: number, now = new Date()) {
	const byDay = new Map(rows.map((r) => [r.day.slice(0, 10), r]));
	const out: StatsDay[] = [];
	const today = Date.UTC(
		now.getUTCFullYear(),
		now.getUTCMonth(),
		now.getUTCDate(),
	);
	for (let i = days - 1; i >= 0; i--) {
		const day = new Date(today - i * 86_400_000).toISOString().slice(0, 10);
		out.push(
			byDay.get(day) ?? { day, views: 0, joins: 0, votes: 0, bumps: 0 },
		);
	}
	return out;
}

// ── Webhook ─────────────────────────────────────────────────────────

export interface Hook {
	webhook_url: string | null;
	secret: string;
	last_status: number | null;
	last_at: string | null;
	failures: number;
}

export async function getHook(listingId: string): Promise<Hook | Unavailable> {
	const res = await call<Hook>('GET', `/listings/${id(listingId)}/hook`);
	if (res === 'anon' || res.status !== 200 || !res.data) return 'unavailable';
	return res.data;
}

export function putHook(
	listingId: string,
	webhookUrl: string | null,
	rotate = false,
) {
	return write('PUT', `/listings/${id(listingId)}/hook`, {
		webhook_url: webhookUrl,
		rotate,
	});
}

export function badgeUrl(listingId: string): string {
	return `https://discord.sh${BALLOT}/listings/${id(listingId)}/badge.svg`;
}

export function botStatsUrl(botId: string): string {
	return `https://discord.sh${BALLOT}/bots/${id(botId)}/stats`;
}

// ── Bots ────────────────────────────────────────────────────────────

export interface BotFields {
	bot_id: string;
	name?: string;
	summary: string;
	description?: string;
	banner_url?: string;
	categories?: number[];
	tags?: string[];
	slug?: string;
	language?: string;
	invite_permissions?: number;
	prefix?: string;
	support_invite?: string;
	website_url?: string;
	source_url?: string;
}

export function submitBot(fields: BotFields & { captcha_token: string }) {
	return write('POST', '/bots', fields);
}

export function updateBot(fields: BotFields) {
	return write('PUT', `/bots/${id(fields.bot_id)}`, fields);
}

// Read as its owner, so a pending listing is shown too.
export async function getListing(
	listingId: string,
): Promise<ListingDetail | Unavailable> {
	const res = await call<ListingDetail>('GET', `/listings/${id(listingId)}`);
	if (res === 'anon' || res.status !== 200 || !res.data) return 'unavailable';
	return res.data;
}

// ── Favorites ───────────────────────────────────────────────────────

export interface Favorite {
	listing_id: string;
	created_at?: string;
	listings: {
		listing_id: string;
		kind: string;
		slug: string | null;
		name: string;
		summary: string;
		icon_url: string | null;
		status: number;
	} | null;
}

export async function loadFavorites(): Promise<
	Favorite[] | 'anon' | Unavailable
> {
	const res = await call<{ favorites: Favorite[] }>('GET', '/favorites');
	if (res === 'anon' || res.status === 401) return 'anon';
	if (res.status !== 200 || !res.data) return 'unavailable';
	return res.data.favorites;
}

export function setFavorite(listingId: string, on: boolean) {
	return write('PUT', `/listings/${id(listingId)}/favorite`, { on });
}

// ── Staff ───────────────────────────────────────────────────────────

export interface QueueItem {
	listing_id: string;
	kind: 'server' | 'bot';
	slug: string | null;
	name: string;
	summary: string;
	icon_url: string | null;
	status: number;
	verified_at: string | null;
	created_at: string;
	open_reports: number;
	reasons: number[];
	details: string[];
	first_report: string | null;
}

export async function staffQueue(): Promise<QueueItem[] | Unavailable> {
	const res = await call<{ queue: QueueItem[] }>('GET', '/staff/queue');
	if (res === 'anon' || res.status !== 200 || !res.data) return 'unavailable';
	return res.data.queue;
}

export function staffSetStatus(
	listingId: string,
	status: number,
	note?: string,
) {
	return write('POST', `/staff/listings/${id(listingId)}/status`, {
		status,
		note: note || undefined,
	});
}

export function staffDismiss(listingId: string) {
	return write('POST', `/staff/listings/${id(listingId)}/dismiss`);
}

export function staffFeature(listingId: string, days: number | null) {
	const until =
		days === null
			? null
			: new Date(Date.now() + days * 86_400_000).toISOString();
	return write('POST', `/staff/listings/${id(listingId)}/feature`, { until });
}

// ── Vanity names ────────────────────────────────────────────────────

export type VanityState = 'active' | 'grace' | 'held' | 'lapsed';

export interface Vanity {
	name: string;
	listing_id: string | null;
	listing_name: string | null;
	/** Null on a free name while it points at a live listing: no clock runs. */
	paid_until: string | null;
	state: VanityState;
	rent: number;
	for_sale: boolean;
	item_id: string;
}

export interface VanityCheck {
	name: string;
	available: boolean;
	rent: number | null;
	message: string;
}

export async function myVanities(): Promise<Vanity[] | Unavailable | 'anon'> {
	const res = await call<{ vanities: Vanity[] }>('GET', '/me/vanities');
	if (res === 'anon' || res.status === 401) return 'anon';
	if (res.status !== 200 || !res.data) return 'unavailable';
	return res.data.vanities;
}

export async function checkVanity(name: string): Promise<VanityCheck | null> {
	const res = await fetch(`${BALLOT}/vanities/${id(name)}`).catch(() => null);
	if (!res?.ok) return null;
	return (await res.json().catch(() => null)) as VanityCheck | null;
}

export function claimVanity(name: string, listingId: string | null) {
	return write('POST', '/vanities', { name, listing_id: listingId });
}

const renewals = heldKeys(undefined, 'dsh-vanity-renewals');

export interface RentNow {
	rent: number;
	total: number;
	currency: string;
}

/**
 * Renews at the rent on the page, or not at all: `price_changed` is what it costs now.
 * One key per order until ballot has said it is done: pressing again after a lost answer pays once.
 */
export async function renewVanity(
	name: string,
	months: number,
	rent: number,
): Promise<Reply & { price_changed?: RentNow | null }> {
	const session = await authBridge.getSession().catch(() => null);
	renewals.owner(session?.user?.id ?? null);
	const order = { name, months };
	const res = await write('POST', `/vanities/${id(name)}/renew`, {
		months,
		idempotency_key: renewals.of(order),
		expected_total: rent * months,
		expected_currency: 'credits',
	});
	if (res.success || res.price_changed) renewals.drop(order);
	if (res.price_changed) {
		const { total, currency } = res.price_changed;
		return {
			...res,
			message: `The price has changed, so nothing was charged. It is ${total.toLocaleString('en')} ${currency} now. Renew again only if you agree to that.`,
		};
	}
	if (!res.unknown) return res;
	return {
		...res,
		message:
			'No answer came back, so the renewal may have gone through. Renewing for the same months again will not charge you twice.',
	};
}

export function pointVanity(name: string, listingId: string | null) {
	return write('PUT', `/vanities/${id(name)}/listing`, {
		listing_id: listingId,
	});
}

/** No user id grants the name to the staff member asking. */
export function staffGrantVanity(
	name: string,
	months: number,
	listingId: string | null,
	userId: string | null,
) {
	return write('POST', `/staff/vanities/${id(name)}/grant`, {
		months,
		listing_id: listingId,
		...(userId ? { user_id: userId } : {}),
	});
}

export function staffReclaimVanity(
	name: string,
	reason: string,
	reserve: boolean,
) {
	return write('POST', `/staff/vanities/${id(name)}/reclaim`, {
		reason,
		reserve,
	});
}
