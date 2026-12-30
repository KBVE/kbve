import {
	useEffect,
	useLayoutEffect,
	useState,
	useSyncExternalStore,
} from 'react';
import {
	CATEGORIES,
	LANGUAGES,
	botInviteUrl,
	buildInviteUrl,
	safeImageUrl,
} from '@/lib/servers';
import type { ListingDetail, ListingLoad, Review } from '@/lib/servers';
import { categoryHref } from '@/lib/servers/categoryPages';
import { bannerHue } from '../servers/ReactServerCard';
import type { VoteResult } from '../servers/ReactServerCard';
import { httpsUrl } from './Stars';

// The page, its reviews and its related listings are three islands over one
// page of markup. This module is what they share, so it is loaded once and
// its store is the one copy of the listing they all read.

export const SITE = 'https://discord.sh';
const KEY_RE = /^[a-z0-9-]{1,32}$/;

export const STATUS: Record<number, string> = {
	3: 'Hidden by staff: only you and staff can see this page.',
	4: 'Banned.',
};

export const number = new Intl.NumberFormat('en');
const relative = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });

export function keyFromPath(): string | null {
	const m = window.location.pathname.match(/^\/s\/([^/]+)\/?$/);
	if (!m?.[1]) return null;
	let key: string;
	try {
		key = decodeURIComponent(m[1]).toLowerCase();
	} catch {
		return null;
	}
	return KEY_RE.test(key) ? key : null;
}

export function ago(iso: string, now: number): string {
	const s = Math.round((Date.parse(iso) - now) / 1000);
	const steps: [Intl.RelativeTimeFormatUnit, number][] = [
		['day', 86400],
		['hour', 3600],
		['minute', 60],
	];
	for (const [unit, size] of steps) {
		if (Math.abs(s) >= size)
			return relative.format(Math.round(s / size), unit);
	}
	return 'just now';
}

/**
 * What the page shows of a listing. discordsh-web's page.rs works out the
 * same things for the markup it writes; a change here is a change there.
 */
export function describe(l: ListingDetail) {
	const isBot = l.kind === 'bot';
	const directory = isBot ? '/bots/' : '/';
	return {
		isBot,
		directory,
		categoryLink: (id: string) =>
			isBot ? `${directory}?category=${id}#directory` : categoryHref(id),
		pageUrl: `${SITE}/s/${l.slug || l.listing_id}`,
		banner: safeImageUrl(l.banner_url),
		icon: safeImageUrl(l.icon_url),
		hue: bannerHue(l.name),
		language: LANGUAGES.find((x) => x.code === l.language),
		categories: l.categories.flatMap((n) => CATEGORIES[n - 1] ?? []),
		// Votes, bumps and the rest are refused for a listing that is not live.
		live: l.status === 1,
		join: isBot
			? botInviteUrl(l.listing_id, l.invite_permissions)
			: l.invite_code && !l.invite_dead
				? buildInviteUrl(l.invite_code)
				: null,
		website: httpsUrl(l.website_url),
		source: httpsUrl(l.source_url),
		listed: new Date(l.created_at).toLocaleDateString('en', {
			month: 'short',
			year: 'numeric',
		}),
	};
}

export type ReviewPage = { reviews: Review[]; total: number };

/** What discordsh-web wrote beside the listing's markup, for the islands. */
export type Seed = { load: ListingLoad; reviews: ReviewPage | null };

export interface ListingState {
	load: ListingLoad | 'loading';
	user: string | null;
	/** Who wrote the page's markup; null until the page island has looked. */
	source: 'server' | 'client' | null;
	reviews: ReviewPage | null;
	/** Moves whenever a slot may have appeared or gone. */
	slots: number;
	voteOther: ((id: string) => Promise<VoteResult>) | null;
}

const INITIAL: ListingState = {
	load: 'loading',
	user: null,
	source: null,
	reviews: null,
	slots: 0,
	voteOther: null,
};

let state = INITIAL;
const listeners = new Set<() => void>();

export function setListingState(
	patch: Partial<ListingState> | ((s: ListingState) => Partial<ListingState>),
) {
	state = {
		...state,
		...(typeof patch === 'function' ? patch(state) : patch),
	};
	for (const l of listeners) l();
}

export function patchListing(
	patch: (l: ListingDetail) => Partial<ListingDetail>,
) {
	setListingState((s) => {
		const l = loaded(s);
		return l
			? { load: { state: 'ok', listing: { ...l, ...patch(l) } } }
			: {};
	});
}

export function useListingState(): ListingState {
	return useSyncExternalStore(
		(cb) => {
			listeners.add(cb);
			return () => listeners.delete(cb);
		},
		() => state,
		() => INITIAL,
	);
}

export function loaded(s: ListingState): ListingDetail | null {
	return s.load !== 'loading' && s.load.state === 'ok'
		? s.load.listing
		: null;
}

export function ssrRoot(): HTMLElement | null {
	return document.querySelector<HTMLElement>('[data-listing-ssr]');
}

export function readSeed(root: HTMLElement | null): Seed | null {
	const text = root?.querySelector('script[data-listing-json]')?.textContent;
	if (!text) return null;
	try {
		const seed = JSON.parse(text) as Partial<Seed> | null;
		const load = seed?.load;
		if (
			!load ||
			(load.state === 'ok'
				? typeof load.listing?.listing_id !== 'string'
				: load.state !== 'missing' && load.state !== 'unavailable')
		)
			return null;
		return { load, reviews: seed?.reviews ?? null };
	} catch {
		return null;
	}
}

export const useIsoLayoutEffect =
	typeof window === 'undefined' ? useEffect : useLayoutEffect;

/**
 * The page's `[data-slot=name]`, once there is one. What the server left in it
 * is a stand-in of the same size, so it is cleared in the same commit that
 * fills it and nothing is painted in between.
 */
export function useSlot(name: string, enabled: boolean): HTMLElement | null {
	const [el, setEl] = useState<HTMLElement | null>(null);
	useIsoLayoutEffect(() => {
		const found = enabled
			? (ssrRoot()?.querySelector<HTMLElement>(`[data-slot="${name}"]`) ??
				null)
			: null;
		if (found === el) return;
		if (found && found.dataset['claimed'] === undefined) {
			found.replaceChildren();
			found.dataset['claimed'] = '';
		}
		setEl(found);
	});
	return el;
}
