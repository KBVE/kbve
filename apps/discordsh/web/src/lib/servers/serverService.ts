import type { ServerCard, SortOption } from './types';
import { CATEGORIES } from './types';
import { listListings } from './discordshEdge';
import type { ListingQuery, ListingsPage } from './discordshEdge';

// ── Category mapping ────────────────────────────────────────────────
// The DB uses 1-based integer category IDs matching CATEGORIES array order.

const CATEGORY_TO_INT = new Map(
	CATEGORIES.map((c, i) => [c.id, i + 1] as const),
);

export async function fetchListings(
	opts: Omit<ListingQuery, 'category'> & { category?: string },
): Promise<ListingsPage> {
	try {
		return await listListings({
			...opts,
			category: opts.category
				? (CATEGORY_TO_INT.get(opts.category) ?? null)
				: null,
		});
	} catch (err) {
		// The sample servers are for a dev server with no ballot behind it;
		// shown live they would pass for real listings.
		if (import.meta.env.DEV && opts.kind !== 'bot') {
			const page = await fetchServersStatic({
				...opts,
				sort: opts.sort as SortOption | undefined,
			});
			return { ...page, legacy: true };
		}
		throw err;
	}
}

// Static JSON fallback for development / offline
async function fetchServersStatic(opts?: {
	category?: string;
	sort?: SortOption;
	page?: number;
	limit?: number;
}): Promise<{ servers: ServerCard[]; total: number }> {
	const res = await fetch('/data/servers.json');
	let servers: ServerCard[] = await res.json();

	if (opts?.category) {
		servers = servers.filter((s) => s.categories.includes(opts.category!));
	}

	const sort = opts?.sort ?? 'votes';
	servers.sort((a, b) => {
		switch (sort) {
			case 'votes':
				return b.vote_count - a.vote_count;
			case 'members':
				return b.member_count - a.member_count;
			default:
				return b.vote_count - a.vote_count;
		}
	});

	const page = opts?.page ?? 1;
	const limit = opts?.limit ?? 24;
	const start = (page - 1) * limit;
	const total = servers.length;

	return {
		servers: servers.slice(start, start + limit),
		total,
	};
}

// ── Helpers ─────────────────────────────────────────────────────────

export function buildInviteUrl(code: string): string {
	// Scheme is pinned and the code is encoded — API data can never break
	// out of the discord.gg path.
	return `https://discord.gg/${encodeURIComponent(code)}`;
}

/** Allow only http(s) image URLs from API data; anything else is dropped. */
export function safeImageUrl(
	url: string | null | undefined,
): string | undefined {
	if (!url) return undefined;
	try {
		const parsed = new URL(url, window.location.origin);
		if (parsed.protocol === 'https:' || parsed.protocol === 'http:') {
			return parsed.href;
		}
	} catch {
		// fall through
	}
	return undefined;
}

export function formatMemberCount(count: number): string {
	if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
	if (count >= 1_000) return `${(count / 1_000).toFixed(1)}K`;
	return count.toString();
}
