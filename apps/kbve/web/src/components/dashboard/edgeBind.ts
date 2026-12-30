import { $auth } from '@kbve/droid/state/auth';
import { initSupa, SUPABASE_URL } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { placeholder, setRows, finder, setText, clock } from './binder';
import {
	DASH,
	TILES,
	fnRowHtml,
	sortFns,
	tileValues,
	type Check,
	type EdgeFn,
} from './edgeView';
import { sessionToken } from './sessionFetch';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

const TIMEOUT_MS = 10_000;
// Every check boots a worker in the functions pod; a tight poll was the
// pod's heaviest load and the reason it read as slow.
const POLL_MS = 180_000;
const PARALLEL = 3;
const CACHE_KEY = 'cache:edge:functions';

interface Manifest {
	version?: string;
	functions?: { name: string; label?: string; description?: string }[];
}

interface Snapshot {
	user_id: string;
	at: number;
	version: string | null;
	fns: EdgeFn[];
}

export interface EdgeDeps {
	token: () => Promise<string | null>;
	fetch: typeof fetch;
	now: () => number;
}

const liveDeps: EdgeDeps = {
	token: sessionToken,
	fetch: (...a) => fetch(...a),
	now: () => performance.now(),
};

export async function pool<T, R>(
	items: readonly T[],
	limit: number,
	run: (item: T) => Promise<R>,
): Promise<R[]> {
	const out = new Array<R>(items.length);
	let next = 0;
	const lane = async () => {
		while (next < items.length) {
			const i = next++;
			out[i] = await run(items[i]);
		}
	};
	await Promise.all(
		Array.from({ length: Math.min(limit, items.length) }, lane),
	);
	return out;
}

export function bindEdge(
	root: HTMLElement,
	deps: EdgeDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let view: View = 'loading';
	let uid: string | null = null;
	let snap: Snapshot | null = null;
	let fromCache = false;
	let busy = false;
	let error: string | null = null;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['edView'] = v;
	};

	const paint = () => {
		const label = $<HTMLElement>('[data-ed-updated]');
		if (label) {
			label.style.color = error ? 'var(--kbve-status-critical)' : '';
			label.title = error ?? '';
			setText(
				label,
				error
					? 'Check failed'
					: fromCache && !busy
						? 'Cached'
						: snap
							? `Checked ${clock(snap.at)}`
							: DASH,
			);
		}
		const btn = $<HTMLButtonElement>('[data-ed-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			btn.toggleAttribute('data-busy', busy);
		}
		const vals = tileValues(snap?.fns ?? null, snap?.version ?? null);
		for (const t of TILES) {
			const el = $<HTMLElement>(`[data-ed-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			setText(el.querySelector('[data-v]'), vals[t.id].value);
		}
		const list = $('[data-ed-fns]');
		if (list)
			setRows(
				list,
				sortFns(snap?.fns ?? [])
					.map(fnRowHtml)
					.join(''),
			);
		placeholder(
			list,
			$<HTMLElement>('[data-ed-empty]'),
			!snap && !error,
			snap?.fns.length ?? 0,
			error && !snap ? error : 'No edge functions',
		);
	};

	const check = async (
		url: string,
		method: string,
		token?: string,
	): Promise<Check & { body?: Manifest }> => {
		const start = deps.now();
		try {
			const res = await deps.fetch(url, {
				method,
				headers: token ? { Authorization: `Bearer ${token}` } : undefined,
				signal: AbortSignal.timeout(TIMEOUT_MS),
			});
			const ms = Math.round(deps.now() - start);
			if (res.status === 403) return { status: 'error', ms, error: 'HTTP 403' };
			if (!res.ok) return { status: 'error', ms, error: `HTTP ${res.status}` };
			const body =
				method === 'GET'
					? ((await res.json().catch(() => undefined)) as Manifest | undefined)
					: undefined;
			return { status: 'ok', ms, body };
		} catch (e) {
			return {
				status: 'error',
				ms: Math.round(deps.now() - start),
				error:
					e instanceof Error && e.name === 'TimeoutError'
						? 'Timeout'
						: 'Unreachable',
			};
		}
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		const id = uid;
		busy = true;
		error = null;
		paint();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const proxied = await check(
				`${DASH_PROXY_BASE}/dashboard/edge/proxy/health`,
				'GET',
				token,
			);
			if (proxied.error === 'HTTP 403') {
				setView('forbidden');
				return;
			}
			const manifest = proxied.body;
			const list = manifest?.functions ?? [];
			if (!list.length) throw new Error('Could not load the function list');
			// health is GET; the rest answer a preflight without running. The
			// direct check follows the proxy one so it meets a warm worker.
			const fns = await pool(
				list,
				PARALLEL,
				async (f): Promise<EdgeFn> => {
					const method = f.name === 'health' ? 'GET' : 'OPTIONS';
					const proxy =
						f.name === 'health'
							? proxied
							: await check(
									`${DASH_PROXY_BASE}/dashboard/edge/proxy/${f.name}`,
									method,
									token,
								);
					const direct = await check(
						`${SUPABASE_URL}/functions/v1/${f.name}`,
						method,
					);
					return {
						name: f.name,
						label: f.label ?? f.name,
						description: f.description ?? '',
						proxy: { status: proxy.status, ms: proxy.ms, error: proxy.error },
						direct: {
							status: direct.status,
							ms: direct.ms,
							error: direct.error,
						},
					};
				},
			);
			if (disposed || uid !== id) return;
			snap = {
				user_id: id,
				at: Date.now(),
				version: manifest?.version ?? null,
				fns,
			};
			fromCache = false;
			try {
				localStorage.setItem(CACHE_KEY, JSON.stringify(snap));
			} catch {
				/* quota */
			}
		} catch (e) {
			error = e instanceof Error ? e.message : 'Check failed';
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const seed = (id: string) => {
		try {
			const s = JSON.parse(
				localStorage.getItem(CACHE_KEY) || 'null',
			) as Snapshot | null;
			if (s?.user_id === id && Array.isArray(s.fns)) {
				snap = s;
				fromCache = true;
			}
		} catch {
			/* ignore */
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			snap = null;
			setView('unauthenticated');
			return paint();
		}
		if (uid === id) return;
		uid = id;
		if (view !== 'forbidden') setView('ready');
		if (!snap) seed(id);
		paint();
		void load();
	};

	const onClick = (e: MouseEvent) => {
		if ((e.target as Element).closest('[data-ed-refresh]')) void load();
	};
	root.addEventListener('click', onClick);

	const early = $auth.get();
	if (early.tone === 'auth' && early.id) seed(early.id);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && view === 'ready') void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		off?.();
		window.clearInterval(timer);
	};
}
