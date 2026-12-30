import { authBridge } from '../authBridge';
import { CATEGORIES } from './types';
import type {
	ListingDetail,
	ListingKind,
	ListingRow,
	Review,
	ServerCard,
	TagCount,
} from './types';

const BALLOT_VOTE_URL = '/api/v1/ballot/vote';

export async function castVote(
	listingId: string,
	captchaToken: string,
): Promise<{ success: boolean; vote_id?: string; message?: string }> {
	const session = await authBridge.getSession();
	if (!session?.access_token) {
		return {
			success: false,
			message: 'Not authenticated. Please sign in.',
		};
	}

	const res = await fetch(BALLOT_VOTE_URL, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			Authorization: `Bearer ${session.access_token}`,
		},
		body: JSON.stringify({
			listing_id: listingId,
			captcha_token: captchaToken,
		}),
	});

	// A refusal carries the database's message; a transport failure, `error`.
	const data = (await res.json().catch(() => ({}))) as {
		success?: boolean;
		vote_id?: string;
		message?: string;
		error?: string;
	};
	return {
		success: res.ok && data.success === true,
		vote_id: data.vote_id,
		message: data.message ?? data.error,
	};
}

const BALLOT_SERVERS_URL = '/api/v1/ballot/servers';

type DirectoryRow = Omit<ServerCard, 'categories' | 'member_count'> & {
	categories: number[];
	member_count: number | null;
};

export async function listServers(params: {
	limit?: number;
	page?: number;
	sort?: string;
	category?: number | null;
}): Promise<{ servers: ServerCard[]; total: number }> {
	const query = new URLSearchParams();
	if (params.limit) query.set('limit', params.limit.toString());
	if (params.page) query.set('page', params.page.toString());
	if (params.sort) query.set('sort', params.sort);
	if (params.category !== null && params.category !== undefined)
		query.set('category', params.category.toString());

	const res = await fetch(`${BALLOT_SERVERS_URL}?${query.toString()}`);
	if (!res.ok) throw new Error(`directory ${res.status}`);
	const data = (await res.json()) as {
		servers: DirectoryRow[];
		total: number;
	};
	return {
		total: data.total,
		servers: data.servers.map((s) => ({
			...s,
			// The database numbers categories from 1 in CATEGORIES order.
			categories: s.categories.flatMap(
				(n) => CATEGORIES[n - 1]?.id ?? [],
			),
			member_count: s.member_count ?? 0,
		})),
	};
}

type ServerReply = {
	success: boolean;
	server_id?: string;
	message?: string;
	bot_invite_url?: string;
	/** The bot is in the guild already; it only lacks the permission. */
	bot_present?: boolean;
};

async function postToBallot(
	url: string,
	body: Record<string, unknown>,
	method: 'POST' | 'PUT' = 'POST',
): Promise<ServerReply> {
	const session = await authBridge.getSession();
	if (!session?.access_token) {
		return {
			success: false,
			message: 'Not authenticated. Please sign in.',
		};
	}
	const res = await fetch(url, {
		method,
		headers: {
			'Content-Type': 'application/json',
			Authorization: `Bearer ${session.access_token}`,
		},
		body: JSON.stringify(body),
	});
	const data = (await res.json().catch(() => ({}))) as ServerReply & {
		error?: string;
	};
	return {
		success: res.ok && data.success === true,
		server_id: data.server_id,
		message: data.message ?? data.error,
		bot_invite_url: data.bot_invite_url,
		bot_present: data.bot_present,
	};
}

export interface ListingFields {
	name: string;
	summary: string;
	invite_code?: string;
	description?: string;
	icon_url?: string;
	banner_url?: string;
	categories?: number[];
	tags?: string[];
}

// The invite names its server, so ballot reads the server id from it. A
// server picked with no invite is one the bot is in: the bot makes the invite.
export async function submitServer(
	params: ListingFields & { captcha_token: string; server_id?: string },
): Promise<ServerReply> {
	return postToBallot(BALLOT_SERVERS_URL, { ...params });
}

export async function updateServer(
	serverId: string,
	params: ListingFields,
): Promise<ServerReply> {
	return postToBallot(
		`${BALLOT_SERVERS_URL}/${encodeURIComponent(serverId)}`,
		{ ...params },
		'PUT',
	);
}

export interface InvitePreview {
	server_id: string;
	name: string | null;
	icon_url: string | null;
	member_count: number | null;
}

/** What an invite leads to, or why it leads nowhere. */
export async function previewInvite(
	code: string,
): Promise<InvitePreview | { error: string }> {
	const session = await authBridge.getSession();
	if (!session?.access_token) return { error: 'Sign in to check an invite.' };
	const res = await fetch(
		`/api/v1/ballot/invites/${encodeURIComponent(code)}`,
		{ headers: { Authorization: `Bearer ${session.access_token}` } },
	);
	const data = (await res.json().catch(() => ({}))) as InvitePreview & {
		error?: string;
	};
	if (!res.ok)
		return { error: data.error ?? 'That invite cannot be checked.' };
	return data;
}

/** The code from anything a person might paste: a bare code or any invite URL. */
export function inviteCode(input: string): string {
	const s = input.trim();
	const m = s.match(
		/^(?:https?:\/\/)?(?:www\.)?(?:discord(?:app)?\.com\/invite|discord\.gg)\/([^/?#\s]+)/i,
	);
	return m?.[1] ?? s;
}

export interface MyListing {
	listing_id: string;
	kind: 'server' | 'bot';
	slug: string | null;
	name: string;
	summary: string;
	description: string | null;
	icon_url: string | null;
	banner_url: string | null;
	categories: number[];
	tags: string[];
	invite_code: string | null;
	vote_count: number;
	status: number;
	verified_at: string | null;
	created_at: string;
	latest_month: { month: string; votes: number }[];
}

export async function myListings(): Promise<
	MyListing[] | 'anon' | 'unavailable'
> {
	const session = await authBridge.getSession();
	if (!session?.access_token) return 'anon';
	const res = await fetch('/api/v1/ballot/me', {
		headers: { Authorization: `Bearer ${session.access_token}` },
	}).catch(() => null);
	if (res?.status === 401) return 'anon';
	if (!res?.ok) return 'unavailable';
	const data = (await res.json()) as { listings: MyListing[] };
	return data.listings;
}

// ── Picking a server you own ─────────────────────────────────────────

export interface OwnedGuild {
	id: string;
	name: string;
	icon_url: string | null;
	member_count: number | null;
	presence_count: number | null;
	/** Has a listing already, by anyone. */
	listed: boolean;
	/** That listing is under this account; if not, the owner can take it over. */
	mine: boolean;
	/** Our bot is in it, so it can make the invite and confirm the owner. */
	bot: boolean;
	/** The link that adds the bot, asking only to create invites. */
	bot_invite_url: string | null;
}

export type GuildsLoad =
	| { state: 'ok'; guilds: OwnedGuild[] }
	| { state: 'anon' }
	/**
	 * Signed in, but with no Discord token that still works. `linked` says
	 * Discord is on this account: if not, signing in with it can land on
	 * another account rather than connect to this one.
	 */
	| { state: 'connect'; linked: boolean }
	| { state: 'unavailable'; message: string };

/**
 * The guilds the visitor owns, read with the Discord token kept at sign-in.
 * Ballot checks that token belongs to the account signed in, so a refused or
 * foreign one is dropped and the visitor is asked to reconnect Discord.
 */
export async function myGuilds(): Promise<GuildsLoad> {
	const session = await authBridge.getSession().catch(() => null);
	if (!session?.access_token) return { state: 'anon' };
	const providers: unknown = session.user?.app_metadata?.providers;
	const linked = Array.isArray(providers) && providers.includes('discord');
	const providerToken = authBridge.getProviderToken('discord');
	if (!providerToken) return { state: 'connect', linked };
	const res = await fetch(`${BALLOT}/me/guilds`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			Authorization: `Bearer ${session.access_token}`,
		},
		body: JSON.stringify({ provider_token: providerToken }),
	}).catch(() => null);
	if (!res)
		return { state: 'unavailable', message: 'Network error. Try again.' };
	if (res.status === 401) return { state: 'anon' };
	const data = (await res.json().catch(() => ({}))) as {
		guilds?: OwnedGuild[];
		reconnect?: boolean;
		error?: string;
	};
	if (data.reconnect) {
		authBridge.clearProviderToken('discord');
		return { state: 'connect', linked };
	}
	if (!res.ok || !data.guilds) {
		return {
			state: 'unavailable',
			message: data.error ?? 'Your servers cannot be listed right now.',
		};
	}
	return { state: 'ok', guilds: data.guilds };
}

/** Whether our bot is in the guild yet; null when it cannot be told. */
export async function botPresent(guildId: string): Promise<boolean | null> {
	const auth = await bearer();
	if (!auth.Authorization) return null;
	const res = await fetch(
		`${BALLOT}/me/guilds/${encodeURIComponent(guildId)}/bot`,
		{ headers: auth },
	).catch(() => null);
	if (!res?.ok) return null;
	const data = (await res.json().catch(() => null)) as {
		present?: boolean;
	} | null;
	return typeof data?.present === 'boolean' ? data.present : null;
}

// Our bot reads the guild's owner from Discord; until it has been added to
// the guild the reply carries the link that adds it.
export async function verifyServer(serverId: string): Promise<ServerReply> {
	return postToBallot(
		`${BALLOT_SERVERS_URL}/${encodeURIComponent(serverId)}/verify`,
		{},
	);
}

// ── Listings ────────────────────────────────────────────────────────

const BALLOT = '/api/v1/ballot';

/** A bearer when there is a session; reads work without one. */
async function bearer(): Promise<Record<string, string>> {
	const session = await authBridge.getSession().catch(() => null);
	return session?.access_token
		? { Authorization: `Bearer ${session.access_token}` }
		: {};
}

export function listingCard(row: ListingRow): ServerCard {
	return {
		server_id: row.listing_id,
		kind: row.kind,
		slug: row.slug,
		name: row.name,
		summary: row.summary,
		icon_url: row.icon_url,
		banner_url: row.banner_url,
		invite_code: row.invite_code ?? '',
		categories: row.categories.flatMap((n) => CATEGORIES[n - 1]?.id ?? []),
		tags: row.tags ?? [],
		language: row.language,
		member_count: row.member_count ?? 0,
		presence_count: row.presence_count,
		server_count: row.server_count,
		vote_count: row.vote_count,
		month_votes: row.month_votes,
		featured: row.featured,
		verified: row.verified,
		is_online: (row.presence_count ?? 0) > 0,
	};
}

export interface ListingQuery {
	kind?: ListingKind;
	limit?: number;
	page?: number;
	sort?: string;
	category?: number | null;
	q?: string;
	tag?: string;
	language?: string;
	nsfw?: boolean;
	featured?: boolean;
}

export interface ListingsPage {
	servers: ServerCard[];
	total: number;
	/**
	 * Read from the old /servers route because /listings is not live: there
	 * is no search, tag or language behind it, and no page per listing.
	 */
	legacy: boolean;
}

/**
 * GET /listings, or GET /servers while the listings migration has not run.
 * The old route knows only category and sort, so a legacy page says so and
 * the caller hides what it cannot honour.
 */
export async function listListings(p: ListingQuery): Promise<ListingsPage> {
	const query = new URLSearchParams();
	if (p.kind) query.set('kind', p.kind);
	if (p.limit) query.set('limit', String(p.limit));
	if (p.page) query.set('page', String(p.page));
	if (p.sort) query.set('sort', p.sort);
	if (p.category != null) query.set('category', String(p.category));
	if (p.q) query.set('q', p.q);
	if (p.tag) query.set('tag', p.tag);
	if (p.language) query.set('language', p.language);
	if (p.nsfw) query.set('nsfw', 'true');
	if (p.featured) query.set('featured', 'true');

	const res = await fetch(`${BALLOT}/listings?${query.toString()}`);
	if (res.ok) {
		const data = (await res.json()) as {
			listings: ListingRow[];
			total: number;
		};
		return {
			servers: data.listings.map(listingCard),
			total: data.total,
			legacy: false,
		};
	}
	// 404 too: a ballot older than the route answers that.
	if (res.status === 503 || res.status === 404) {
		if (p.featured || p.kind === 'bot') {
			return { servers: [], total: 0, legacy: true };
		}
		const old = await listServers({
			limit: p.limit,
			page: p.page,
			sort: legacySort(p.sort),
			category: p.category ?? null,
		});
		return { ...old, legacy: true };
	}
	throw new Error(`listings ${res.status}`);
}

function legacySort(sort: string | undefined): string {
	return sort === 'members' || sort === 'newest' || sort === 'bumped'
		? sort
		: 'votes';
}

export type ListingLoad =
	| { state: 'ok'; listing: ListingDetail }
	| { state: 'missing' }
	| { state: 'unavailable' };

export async function getListing(key: string): Promise<ListingLoad> {
	const res = await fetch(`${BALLOT}/listings/${encodeURIComponent(key)}`, {
		headers: await bearer(),
	}).catch(() => null);
	if (res?.status === 404) {
		// The route itself missing answers 404 without a body worth reading.
		const data = (await res.json().catch(() => null)) as {
			error?: string;
		} | null;
		return data?.error === 'Listing not found'
			? { state: 'missing' }
			: { state: 'unavailable' };
	}
	if (!res?.ok) return { state: 'unavailable' };
	const listing = (await res.json()) as ListingDetail;
	return { state: 'ok', listing };
}

export async function listReviews(
	listingId: string,
	page = 1,
	limit = 20,
): Promise<{ reviews: Review[]; total: number } | null> {
	const res = await fetch(
		`${BALLOT}/listings/${encodeURIComponent(listingId)}/reviews?page=${page}&limit=${limit}`,
	).catch(() => null);
	if (!res?.ok) return null;
	return (await res.json()) as { reviews: Review[]; total: number };
}

/** Empty when the route is not live: a strip of tags is decoration. */
export async function popularTags(
	kind: ListingKind = 'server',
	limit = 40,
): Promise<TagCount[]> {
	const res = await fetch(`${BALLOT}/tags?kind=${kind}&limit=${limit}`).catch(
		() => null,
	);
	if (!res?.ok) return [];
	const data = (await res.json().catch(() => null)) as {
		tags?: TagCount[];
	} | null;
	return data?.tags ?? [];
}

/**
 * Top listings of a kind in one category. No legacy fallback and no throw:
 * it is an extra on a listing's page, so anything but a clean answer is none.
 */
export async function relatedListings(
	kind: ListingKind,
	category: number | null,
	limit: number,
): Promise<ServerCard[]> {
	const query = new URLSearchParams({ kind });
	if (category != null) query.set('category', String(category));
	query.set('limit', String(limit));
	query.set('sort', 'votes');
	const res = await fetch(`${BALLOT}/listings?${query.toString()}`).catch(
		() => null,
	);
	if (!res?.ok) return [];
	const data = (await res.json().catch(() => null)) as {
		listings?: unknown;
	} | null;
	return Array.isArray(data?.listings)
		? (data.listings as ListingRow[]).map(listingCard)
		: [];
}

export function recordEvent(listingId: string, event: 'view' | 'join'): void {
	void fetch(`${BALLOT}/listings/${encodeURIComponent(listingId)}/events`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ event }),
		// A join opens Discord in the same gesture; the count must outlive it.
		keepalive: true,
	}).catch(() => undefined);
}

export interface ActionReply {
	success: boolean;
	message?: string;
	/** No session: the caller asks for a sign-in rather than showing this. */
	anon?: boolean;
	bumped_at?: string | null;
	review_id?: string | null;
}

async function act(
	method: 'POST' | 'PUT' | 'DELETE',
	path: string,
	body?: Record<string, unknown>,
): Promise<ActionReply> {
	const auth = await bearer();
	if (!auth.Authorization) {
		return { success: false, anon: true, message: 'Sign in first.' };
	}
	const res = await fetch(`${BALLOT}${path}`, {
		method,
		headers: body ? { ...auth, 'Content-Type': 'application/json' } : auth,
		body: body ? JSON.stringify(body) : undefined,
	}).catch(() => null);
	if (!res) return { success: false, message: 'Network error. Try again.' };
	if (res.status === 401) {
		return { success: false, anon: true, message: 'Sign in again.' };
	}
	if (res.status === 503) {
		return { success: false, message: 'Not available yet.' };
	}
	const data = (await res.json().catch(() => ({}))) as ActionReply & {
		error?: string;
	};
	return {
		...data,
		success: res.ok && data.success === true,
		message: data.message ?? data.error,
	};
}

const listingPath = (id: string, rest: string) =>
	`/listings/${encodeURIComponent(id)}/${rest}`;

export const bumpListing = (id: string, captcha_token: string) =>
	act('POST', listingPath(id, 'bump'), { captcha_token });

export const setFavorite = (id: string, on: boolean) =>
	act('PUT', listingPath(id, 'favorite'), { on });

export const setReminder = (id: string, on: boolean) =>
	act('PUT', listingPath(id, 'reminder'), { on });

export const putReview = (id: string, rating: number, body: string) =>
	act('PUT', listingPath(id, 'review'), {
		rating,
		...(body.trim() ? { body: body.trim() } : {}),
	});

export const deleteReview = (id: string) =>
	act('DELETE', listingPath(id, 'review'));

export const replyReview = (reviewId: string, reply: string | null) =>
	act('PUT', `/reviews/${encodeURIComponent(reviewId)}/reply`, { reply });

export const reportListing = (
	id: string,
	reason: number,
	detail: string,
	captcha_token: string,
) =>
	act('POST', listingPath(id, 'report'), {
		reason,
		...(detail.trim() ? { detail: detail.trim() } : {}),
		captcha_token,
	});

/** The page a listing is reached at: its slug when it has one. */
export function listingHref(l: { slug?: string | null; server_id: string }) {
	return `/s/${encodeURIComponent(l.slug || l.server_id)}`;
}

export function botInviteUrl(botId: string, permissions: number | null) {
	const q = new URLSearchParams({
		client_id: botId,
		scope: 'bot applications.commands',
		permissions: String(permissions ?? 0),
	});
	return `https://discord.com/oauth2/authorize?${q.toString().replace(/\+/g, '%20')}`;
}
