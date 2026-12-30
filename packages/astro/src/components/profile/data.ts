import { map } from 'nanostores';

export interface ProfileLink {
	username?: string | null;
	avatar_url?: string | null;
}

/** The public `/api/v1/profile/{username}` shape: no account ids or game state. */
export interface Profile {
	username: string;
	connected_providers: string[];
	discord?: ProfileLink & {
		role_names?: string[];
		is_guild_member?: boolean;
	};
	github?: ProfileLink;
	twitch?: ProfileLink & { is_live?: boolean };
	rentearth?: {
		active_character?: {
			summary?: { display_name?: string; level?: number };
		} | null;
	};
}

let apiBase = 'https://kbve.com';

/** Origin serving /api/v1/profile and the /@name pages. */
export function setProfileApiBase(base: string): void {
	apiBase = base.replace(/\/+$/, '');
}

const USERNAME_RE = /^[a-zA-Z0-9_-]{3,63}$/;

/** The profile service answers anything else with a 400; skip the round trip. */
export function isProfileName(nick: string): boolean {
	return USERNAME_RE.test(nick.trim());
}

export function profileUrl(nick: string): string {
	return `${apiBase}/@${encodeURIComponent(nick)}`;
}

export function profileAvatar(p: Profile): string {
	return (
		p.discord?.avatar_url ||
		p.github?.avatar_url ||
		p.twitch?.avatar_url ||
		''
	);
}

/** Inside this window a known profile is served without asking the service. */
const FRESH_MS = 10 * 60 * 1000;
const PREFETCH_CONCURRENCY = 4;

/** Keyed by lowercased username; null means the service has no such user. */
export const $profiles = map<Record<string, Profile | null>>({});

export function profileKey(nick: string): string {
	return nick.trim().toLowerCase();
}

interface CachedProfile {
	profile: unknown | null;
	fetched_at: number;
}

interface ProfileCache {
	getChatProfile(username: string): Promise<CachedProfile | null>;
	putChatProfile(username: string, profile: unknown | null): Promise<void>;
}

// droid's db-worker, once the host has booted it. Before that, or on a page
// without it, profiles still load and simply are not kept past the page.
function cache(): ProfileCache | null {
	return ((window as any).kbve?.api as ProfileCache | undefined) ?? null;
}

const checkedAt = new Map<string, number>();
const remote = new Map<string, Promise<Profile | null>>();
const loading = new Map<string, Promise<Profile | null>>();

function settle(key: string, profile: Profile | null, at: number): void {
	checkedAt.set(key, at);
	$profiles.setKey(key, profile);
}

function fetchRemote(key: string): Promise<Profile | null> {
	const pending = remote.get(key);
	if (pending) return pending;

	const req = fetch(
		`${apiBase}/api/v1/profile/${encodeURIComponent(key)}`,
		{ headers: { accept: 'application/json' } },
	)
		.then(async (res) => {
			if (res.status !== 404 && !res.ok) {
				throw new Error(`profile ${res.status}`);
			}
			const profile =
				res.status === 404 ? null : ((await res.json()) as Profile);
			settle(key, profile, Date.now());
			cache()
				?.putChatProfile(key, profile)
				.catch(() => {});
			return profile;
		})
		.finally(() => remote.delete(key));

	remote.set(key, req);
	return req;
}

async function readCache(key: string): Promise<CachedProfile | null> {
	try {
		return (await cache()?.getChatProfile(key)) ?? null;
	} catch {
		return null;
	}
}

/**
 * Resolves as soon as any answer is known -- memory, then IndexedDB, then the
 * service -- and refreshes a stale one in the background, which lands in
 * $profiles for whoever is subscribed.
 */
export function loadProfile(nick: string): Promise<Profile | null> {
	const key = profileKey(nick);
	if (!isProfileName(key)) return Promise.resolve(null);

	const pending = loading.get(key);
	if (pending) return pending;

	const req = (async () => {
		if (!checkedAt.has(key)) {
			const row = await readCache(key);
			if (row) settle(key, row.profile as Profile | null, row.fetched_at);
		}
		const at = checkedAt.get(key);
		if (at === undefined) return fetchRemote(key);
		if (Date.now() - at >= FRESH_MS) fetchRemote(key).catch(() => {});
		return $profiles.get()[key] ?? null;
	})().finally(() => loading.delete(key));

	loading.set(key, req);
	return req;
}

const queue: string[] = [];
const queued = new Set<string>();
let running = 0;

function pump(): void {
	while (running < PREFETCH_CONCURRENCY && queue.length > 0) {
		const key = queue.shift()!;
		running++;
		loadProfile(key)
			.catch(() => {})
			.finally(() => {
				running--;
				queued.delete(key);
				pump();
			});
	}
}

/** For lists: a few lookups at a time, and none for a name already known. */
export function prefetchProfiles(nicks: string[]): void {
	for (const nick of nicks) {
		const key = profileKey(nick);
		if (!isProfileName(key) || checkedAt.has(key) || queued.has(key)) {
			continue;
		}
		queued.add(key);
		queue.push(key);
	}
	pump();
}
