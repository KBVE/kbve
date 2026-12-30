import { useCallback, useEffect, useRef, useState } from 'react';
import { commands, type ForgeAuthStatus } from '@/bindings';
import { loadCached, saveCached, type CacheKind } from '@/lib/forgeCache';
import { sameList } from '@/lib/forgeBoard';

/** Views stay mounted for the app's life. Issues take several pages, so they are read less often. */
const POLL_MS: Record<CacheKind, number> = {
	mrs: 2 * 60_000,
	issues: 10 * 60_000,
};

const AUTH_TTL_MS = 5 * 60_000;
let auth: { at: number; status: Promise<ForgeAuthStatus> } | null = null;

/** One glab auth check shared by every panel, kept for five minutes. */
export function forgeAuth(force = false): Promise<ForgeAuthStatus> {
	if (force || !auth || Date.now() - auth.at > AUTH_TTL_MS) {
		const status = commands.checkGhAuth().catch(
			(err: unknown): ForgeAuthStatus => ({
				authenticated: false,
				username: null,
				scopes: [],
				error: err instanceof Error ? err.message : String(err),
			}),
		);
		auth = { at: Date.now(), status };
	}
	return auth.status;
}

type Fetched<T> = { status: 'ok'; data: T[] } | { status: 'error'; error: string };

interface ForgeList<T> {
	items: T[];
	auth: ForgeAuthStatus | null;
	error: string | null;
	fetchedAt: string | null;
	/** Nothing to show yet: no cache and the first fetch is out. */
	loading: boolean;
	refreshing: boolean;
	refresh: () => Promise<void>;
}

/**
 * The cached list shows at once; the auth check and the fetch run side by side behind it,
 * and an unchanged result is neither rendered nor written again.
 */
export function useForgeList<T extends { number: number; updated_at: string }>(
	kind: CacheKind,
	repo: string,
	fetch: (repo: string) => Promise<Fetched<T>>,
): ForgeList<T> {
	const [items, setItems] = useState<T[]>([]);
	const [authStatus, setAuthStatus] = useState<ForgeAuthStatus | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [fetchedAt, setFetchedAt] = useState<string | null>(null);
	const [loading, setLoading] = useState(true);
	const [refreshing, setRefreshing] = useState(false);
	const current = useRef<T[]>([]);
	const generation = useRef(0);
	const fetchRef = useRef(fetch);
	fetchRef.current = fetch;

	const load = useCallback(
		async (fromCache: boolean) => {
			const gen = ++generation.current;
			const live = () => gen === generation.current;
			setError(null);
			setRefreshing(true);
			if (fromCache) {
				const cached = await loadCached<T>(kind, repo);
				if (!live()) return;
				current.current = cached?.items ?? [];
				setItems(current.current);
				setFetchedAt(cached?.fetchedAt ?? null);
				setLoading(!cached);
			}
			const [status, result] = await Promise.all([
				forgeAuth(),
				fetchRef.current(repo).catch(
					(err: unknown): Fetched<T> => ({
						status: 'error',
						error: err instanceof Error ? err.message : String(err),
					}),
				),
			]);
			if (!live()) return;
			setAuthStatus(status);
			if (result.status === 'ok') {
				if (!sameList(current.current, result.data)) {
					current.current = result.data;
					setItems(result.data);
				}
				setFetchedAt(await saveCached(kind, repo, result.data));
			} else if (status.authenticated) {
				setError(result.error);
			}
			if (!live()) return;
			setLoading(false);
			setRefreshing(false);
		},
		[kind, repo],
	);

	useEffect(() => {
		void load(true);
	}, [load]);

	const refresh = useCallback(() => load(false), [load]);

	useEffect(() => {
		const timer = setInterval(() => void refresh(), POLL_MS[kind]);
		return () => clearInterval(timer);
	}, [refresh, kind]);

	return {
		items,
		auth: authStatus,
		error,
		fetchedAt,
		loading,
		refreshing,
		refresh,
	};
}
