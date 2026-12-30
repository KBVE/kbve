import { load, type Store } from '@tauri-apps/plugin-store';

/** Last-fetched issues and merge requests per repo, so the board opens on them. */
const FILE = 'forge_cache.json';

export type CacheKind = 'issues' | 'mrs';

export interface Cached<T> {
	items: T[];
	fetchedAt: string;
}

let _store: Promise<Store> | null = null;
function store(): Promise<Store> {
	if (!_store) _store = load(FILE, { autoSave: true, defaults: {} });
	return _store;
}

export async function loadCached<T>(
	kind: CacheKind,
	repo: string,
): Promise<Cached<T> | null> {
	try {
		return (await (await store()).get<Cached<T>>(`${kind}:${repo}`)) ?? null;
	} catch {
		return null;
	}
}

export async function saveCached<T>(
	kind: CacheKind,
	repo: string,
	items: T[],
): Promise<string> {
	const fetchedAt = new Date().toISOString();
	try {
		await (await store()).set(`${kind}:${repo}`, { items, fetchedAt });
	} catch {
		// The board still works from live data when the store is unavailable.
	}
	return fetchedAt;
}

export async function loadActiveRepo(): Promise<string | null> {
	try {
		return (await (await store()).get<string>('repo')) ?? null;
	} catch {
		return null;
	}
}

export async function saveActiveRepo(repo: string): Promise<void> {
	try {
		await (await store()).set('repo', repo);
	} catch {
		// Falls back to the default repo next launch.
	}
}

export function fetchedAgo(iso: string | null): string {
	if (!iso) return '';
	const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
	if (mins < 1) return 'just now';
	if (mins < 60) return `${mins}m ago`;
	const hours = Math.round(mins / 60);
	return hours < 24 ? `${hours}h ago` : `${Math.round(hours / 24)}d ago`;
}

/** The local checkout of a repo that workers branch from, found once and remembered. */
export async function loadCheckout(repo: string): Promise<string | null> {
	try {
		return (await (await store()).get<string>(`checkout:${repo}`)) ?? null;
	} catch {
		return null;
	}
}

export async function saveCheckout(repo: string, path: string): Promise<void> {
	try {
		await (await store()).set(`checkout:${repo}`, path);
	} catch {
		// Found again next time.
	}
}
