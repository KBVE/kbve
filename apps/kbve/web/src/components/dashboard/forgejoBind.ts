import { $auth } from '@kbve/droid/state/auth';
import { initSupa, getSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { placeholder, setHtml, setRows, finder, setText } from './binder';
import { FORGEJO_PAGE_LIMIT, forgejoRepoTotal } from './homeStatus';
import {
	ago,
	byUpdated,
	counts,
	filterRepos,
	latestHtml,
	repoRowHtml,
	sizeOf,
	storageHtml,
	summary,
	toRepo,
	type RawRepo,
	type Repo,
	type RepoFilter,
} from './forgejoView';

// The read-only proxy, not /dashboard/forgejo/api: that typed surface lived in
// the retired kbve server, and the proxy refuses every write by policy.
const PROXY = `${DASH_PROXY_BASE}/dashboard/forgejo/proxy/api/v1`;
const POLL_MS = 60_000;
const TIMEOUT_MS = 15_000;
// A runaway owner list cannot turn one visit into dozens of requests.
const MAX_PAGES = 10;
export const FORGEJO_CACHE = 'cache:forgejo:board';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

interface Snapshot {
	user_id: string;
	at: number;
	total: number;
	exact: boolean;
	repos: Repo[];
}

export class HttpError extends Error {
	constructor(public status: number) {
		super(`HTTP ${status}`);
	}
}

export interface RepoPage {
	repos: RawRepo[];
	total: string | null;
}

export interface ForgejoDeps {
	token: () => Promise<string | null>;
	page: (token: string, page: number) => Promise<RepoPage>;
}

const liveDeps: ForgejoDeps = {
	token: async () => {
		const res = await Promise.race([
			getSupa().getSession(),
			new Promise<null>((r) => setTimeout(() => r(null), TIMEOUT_MS)),
		]).catch(() => null);
		return (res?.session?.access_token as string | undefined) ?? null;
	},
	page: async (token, page) => {
		const res = await fetch(
			`${PROXY}/repos/search?limit=${FORGEJO_PAGE_LIMIT}&page=${page}&sort=updated`,
			{ headers: { Authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(TIMEOUT_MS) },
		);
		if (!res.ok) throw new HttpError(res.status);
		const json = (await res.json()) as { data?: RawRepo[] } | RawRepo[];
		const repos = Array.isArray(json) ? json : Array.isArray(json?.data) ? json.data : [];
		return { repos, total: res.headers.get('X-Total-Count') };
	},
};

function readCache(uid: string): Snapshot | null {
	try {
		const s = JSON.parse(localStorage.getItem(FORGEJO_CACHE) || 'null');
		return s?.user_id === uid && Number.isFinite(s.at) && Array.isArray(s.repos) ? s : null;
	} catch {
		return null;
	}
}

function writeCache(s: Snapshot): void {
	try {
		localStorage.setItem(FORGEJO_CACHE, JSON.stringify(s));
	} catch {
		/* quota */
	}
}

const clock = (t: number) => new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

export function bindForgejo(
	root: HTMLElement,
	deps: ForgejoDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let view: View = 'loading';
	let filter: RepoFilter = 'all';
	let query = '';
	let snap: Snapshot | null = null;
	let fromCache = false;
	let busy = false;
	let error: string | null = null;
	let uid: string | null = null;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['fjView'] = v;
	};

	const paintToolbar = () => {
		const age = snap ? ago(new Date(snap.at).toISOString(), Date.now()) : '';
		const label = $<HTMLElement>('[data-fj-updated]');
		if (label) {
			label.toggleAttribute('data-failed', !!error);
			label.title = error ?? '';
			setText(label, error ? 'Could not refresh' : fromCache ? `Saved copy, ${age}` : snap ? `Updated ${clock(snap.at)}` : '…');
		}
		const btn = $<HTMLButtonElement>('[data-fj-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			setText(btn, busy ? 'Refreshing…' : 'Refresh');
		}
		const failed = $<HTMLElement>('[data-fj-error]');
		if (failed) {
			failed.hidden = !error;
			setText(
				$('[data-fj-error-text]'),
				error ? (snap ? `Showing the copy from ${age}; ${error.toLowerCase()}.` : `Forgejo unavailable: ${error.toLowerCase()}.`) : '',
			);
		}
	};

	const paintStats = () => {
		const now = Date.now();
		if (!snap) return;
		const s = summary(snap.repos);
		const sampled = snap.repos.length;
		const partial = sampled < snap.total;
		setText($('[data-fj-stat="repos"]'), `${snap.total.toLocaleString()}${snap.exact ? '' : '+'}`);
		setText(
			$('[data-fj-stat-note="repos"]'),
			[s.priv && `${s.priv} private`, s.mirrors && `${s.mirrors} mirror${s.mirrors === 1 ? '' : 's'}`].filter(Boolean).join(', ') ||
				'All public',
		);
		setText($('[data-fj-stat="pulls"]'), s.pulls.toLocaleString());
		setText($('[data-fj-stat-note="pulls"]'), s.pulls ? `Across ${s.pullRepos} repo${s.pullRepos === 1 ? '' : 's'}` : 'Nothing waiting on review');
		setText($('[data-fj-stat="issues"]'), s.issues.toLocaleString());
		setText($('[data-fj-stat-note="issues"]'), s.issues ? `Across ${s.issueRepos} repo${s.issueRepos === 1 ? '' : 's'}` : 'None open');
		setText($('[data-fj-stat="storage"]'), sizeOf(s.sizeKb));
		setText($('[data-fj-stat-note="storage"]'), partial ? `Newest ${sampled} of ${snap.total} repos` : 'Git data, all repos');
		const latest = $('[data-fj-latest]');
		if (latest) setHtml(latest, latestHtml(snap.repos, now));
	};

	const paintRepos = () => {
		const all = snap?.repos ?? [];
		const c = counts(all);
		for (const b of root.querySelectorAll<HTMLButtonElement>('[data-fj-filter]')) {
			const id = b.dataset['fjFilter'] as RepoFilter;
			b.setAttribute('aria-pressed', String(id === filter));
			const n = b.querySelector('[data-fj-count]');
			setText(n, snap ? String(c[id]) : '');
		}
		const rows = filterRepos(all, filter, query);
		const now = Date.now();
		const list = $('[data-fj-repos]');
		if (list) setRows(list, rows.map((r) => repoRowHtml(r, now)).join(''));
		placeholder(
			list,
			$<HTMLElement>('[data-fj-empty]'),
			!snap && !error,
			rows.length,
			!snap ? '' : query || filter !== 'all' ? 'No repositories match.' : 'No repositories yet.',
		);
		const more = $<HTMLElement>('[data-fj-more]');
		if (more) {
			more.hidden = !snap || snap.repos.length >= snap.total;
			setText(more, snap ? `Showing the ${snap.repos.length} most recently updated of ${snap.total}.` : '');
		}
	};

	const paintStorage = () => {
		const list = $('[data-fj-storage]');
		const html = snap ? storageHtml(snap.repos) : '';
		if (list) setRows(list, html);
		placeholder(list, $<HTMLElement>('[data-fj-storage-empty]'), !snap && !error, html ? 1 : 0, snap ? 'Every repository is empty.' : '');
	};

	const paint = () => {
		paintToolbar();
		paintStats();
		paintRepos();
		paintStorage();
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		const id = uid;
		busy = true;
		paintToolbar();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const first = await deps.page(token, 1);
			const raw = [...first.repos];
			let last = first.repos.length;
			for (let p = 2; p <= MAX_PAGES && last >= FORGEJO_PAGE_LIMIT; p++) {
				const next = await deps.page(token, p);
				raw.push(...next.repos);
				last = next.repos.length;
			}
			if (disposed || uid !== id) return;
			// A short last page means the walk reached the end, so the count is
			// exact even when the proxy strips X-Total-Count.
			const { total, exact } = forgejoRepoTotal(first.total, raw.length, last < FORGEJO_PAGE_LIMIT ? Infinity : 0);
			snap = { user_id: id, at: Date.now(), total, exact, repos: raw.map(toRepo).sort(byUpdated) };
			fromCache = false;
			error = null;
			writeCache(snap);
		} catch (e) {
			if (disposed || uid !== id) return;
			if (e instanceof HttpError && e.status === 403) {
				snap = null;
				setView('forbidden');
			} else
				error =
					e instanceof HttpError && e.status === 503
						? 'The Forgejo proxy is not configured'
						: e instanceof HttpError && e.status === 401
							? 'Session rejected, sign in again'
							: e instanceof Error
								? e.message
								: 'Failed to load repositories';
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			snap = null;
			setView('unauthenticated');
			paint();
			return;
		}
		if (uid === id) return;
		uid = id;
		if (view !== 'forbidden') setView('ready');
		const cached = readCache(id);
		if (cached) {
			snap = cached;
			fromCache = true;
		}
		paint();
		void load();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const f = t.closest<HTMLElement>('[data-fj-filter]');
		if (f) {
			filter = f.dataset['fjFilter'] as RepoFilter;
			return paintRepos();
		}
		if (t.closest('[data-fj-refresh], [data-fj-retry]')) void load();
	};
	const onInput = (e: Event) => {
		const t = e.target as HTMLInputElement;
		if (!t.matches('[data-fj-search]')) return;
		query = t.value;
		paintRepos();
	};
	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);

	const { id } = $auth.get();
	const early = id ? readCache(id) : null;
	if (early) {
		snap = early;
		fromCache = true;
	}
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
		root.removeEventListener('input', onInput);
		off?.();
		window.clearInterval(timer);
	};
}
