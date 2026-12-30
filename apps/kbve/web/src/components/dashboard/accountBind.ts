import { $auth, AuthFlags, hasAuthFlag } from '@kbve/droid/state/auth';
import { GetBalanceResponseSchema, LedgerPageSchema } from '@kbve/proto/wallet-schema';
import { initSupa } from '@/lib/supa';
import { SUPABASE_ANON_KEY, SUPABASE_URL } from '@/lib/supa-config';
import { placeholder, setRows, finder, setText } from './binder';
import { get, sessionToken } from './sessionFetch';
import {
	DASH,
	PROVIDERS,
	balanceSeries,
	deviceRows,
	formatBytes,
	ledgerRowHtml,
	replyRowHtml,
	threadRowHtml,
	type Balance,
	type ForumReply,
	type ForumThread,
	type LedgerRow,
} from './accountView';

type View = 'loading' | 'unauthenticated' | 'ready';

const TIMEOUT_MS = 15_000;
const RECENT = 6;
const POSTS = 5;
const WALLET_CACHE = 'cache:account:wallet';
const FORUM_CACHE = 'cache:account:forum';
const PROFILE_CACHE = 'cache:profile:me';

interface WalletSnap {
	user_id: string;
	balance: Balance | null;
	rows: LedgerRow[];
}

export interface ForumPosts {
	threads: ForumThread[];
	replies: ForumReply[];
}

interface ForumSnap extends ForumPosts {
	user_id: string;
}

interface Profile {
	email?: string;
	username?: string;
	connected_providers?: string[];
	discord?: { avatar_url?: string };
	github?: { avatar_url?: string };
	twitch?: { avatar_url?: string };
}

export interface AccountDeps {
	token: () => Promise<string | null>;
	get: <T>(path: string, token: string) => Promise<T>;
	forum: (uid: string, token: string) => Promise<ForumPosts>;
	chart: () => Promise<typeof import('./accountChart')>;
	clear: () => Promise<void>;
	nav: () => Navigator;
}

// Straight to PostgREST's forum schema: RLS already shows an author their own
// drafts and everyone the rest, so no service endpoint stands in between.
async function forumPosts(uid: string, token: string): Promise<ForumPosts> {
	const read = async <T>(table: string, query: string): Promise<T[]> => {
		const res = await fetch(`${SUPABASE_URL}/rest/v1/${table}?${query}`, {
			headers: {
				apikey: SUPABASE_ANON_KEY,
				Authorization: `Bearer ${token}`,
				'Accept-Profile': 'forum',
			},
			signal: AbortSignal.timeout(TIMEOUT_MS),
		});
		if (!res.ok) throw new Error(`HTTP ${res.status}`);
		return (await res.json()) as T[];
	};
	const who = `author_id=eq.${encodeURIComponent(uid)}`;
	const [threads, replies] = await Promise.all([
		read<ForumThread>(
			'threads',
			`select=id,title,slug,status,comment_count,last_activity_at,space:spaces!threads_space_id_fkey(slug,name)&${who}&order=last_activity_at.desc&limit=${POSTS}`,
		),
		read<ForumReply>(
			'comments',
			`select=id,thread_id,body,score,created_at,thread:threads!comments_thread_id_fkey(title,slug)&${who}&status=eq.active&order=created_at.desc&limit=${POSTS}`,
		),
	]);
	return { threads, replies };
}

async function clearAll(): Promise<void> {
	try {
		localStorage.clear();
		sessionStorage.clear();
	} catch {
		/* unavailable */
	}
	try {
		const dbs = (await indexedDB.databases?.()) ?? [];
		await Promise.all(
			dbs
				.map((d) => d.name)
				.filter((n): n is string => !!n)
				.map(
					(n) =>
						new Promise<void>((done) => {
							const req = indexedDB.deleteDatabase(n);
							req.onsuccess = req.onerror = req.onblocked = () => done();
						}),
				),
		);
	} catch {
		/* unavailable */
	}
	try {
		const keys = await caches.keys();
		await Promise.all(keys.map((k) => caches.delete(k)));
	} catch {
		/* unavailable */
	}
	try {
		const ch = new BroadcastChannel('kbve-droid-sync');
		ch.postMessage({ type: 'profile-clear' });
		ch.close();
	} catch {
		/* unavailable */
	}
}

const liveDeps: AccountDeps = {
	token: sessionToken,
	get,
	forum: forumPosts,
	chart: () => import('./accountChart'),
	clear: clearAll,
	nav: () => navigator,
};

function readJson<T>(key: string): T | null {
	try {
		return JSON.parse(localStorage.getItem(key) || 'null') as T | null;
	} catch {
		return null;
	}
}

function sparkPath(values: readonly number[]): string {
	if (values.length < 2) return '';
	const min = Math.min(...values);
	const span = Math.max(...values) - min || 1;
	return values
		.map(
			(v, i) =>
				`${i ? 'L' : 'M'}${((i / (values.length - 1)) * 100).toFixed(1)} ${(23 - ((v - min) / span) * 22).toFixed(1)}`,
		)
		.join('');
}

export function bindAccount(
	root: HTMLElement,
	deps: AccountDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const $$ = <T extends Element>(s: string) =>
		Array.from(root.querySelectorAll<T>(s));

	let uid: string | null = null;
	let wallet: WalletSnap | null = null;
	let walletErr: string | null = null;
	let forum: ForumSnap | null = null;
	let forumErr: string | null = null;
	let armTimer = 0;
	let disposed = false;
	let tab: 'recent' | 'credits' | 'khash' = 'recent';
	let unchart: (() => void) | null = null;
	let chartGen = 0;

	const setView = (v: View) => {
		if (v === 'unauthenticated')
			document.documentElement.removeAttribute('data-session-hint');
		root.dataset['acView'] = v;
	};

	const paintProfile = () => {
		const a = $auth.get();
		const env = readJson<{ user_id?: string; profile?: Profile }>(
			PROFILE_CACHE,
		);
		const p = env?.user_id === a.id ? (env.profile ?? {}) : {};
		const username = a.username || p.username || '';
		setText($('[data-ac-username]'), username ? `@${username}` : a.name || DASH);
		setText($('[data-ac-email]'), p.email || ' ');
		setText($('[data-ac-initial]'), (username || a.name || '?').charAt(0));
		const img = $<HTMLImageElement>('[data-ac-avatar-img]');
		const src =
			a.avatar ||
			p.discord?.avatar_url ||
			p.github?.avatar_url ||
			p.twitch?.avatar_url ||
			'';
		if (img) {
			if (src && img.getAttribute('src') !== src) img.src = src;
			img.hidden = !src;
			img.onerror = () => (img.hidden = true);
		}
		const staff = $<HTMLElement>('[data-ac-staff]');
		if (staff) staff.hidden = !hasAuthFlag(a.flags, AuthFlags.STAFF);
		const linked = new Set(
			(p.connected_providers ?? []).concat(
				PROVIDERS.filter((k) => !!(p as Record<string, unknown>)[k]),
			),
		);
		for (const el of $$<HTMLElement>('[data-ac-provider]'))
			el.dataset['on'] = String(linked.has(el.dataset['acProvider'] ?? ''));
		const pub = $<HTMLAnchorElement>('[data-ac-public]');
		if (pub) pub.href = username ? `/@${username}` : '/';
	};

	const paintWallet = () => {
		const b = wallet?.balance;
		for (const c of ['credits', 'khash'] as const) {
			setText(
				$(`[data-ac-balance="${c}"]`),
				b ? b[c].toLocaleString() : walletErr ? '?' : DASH,
			);
			const path = $(`[data-ac-spark="${c}"]`);
			const d = sparkPath(balanceSeries(wallet?.rows ?? [], c));
			if (path) {
				if (d) path.setAttribute('d', d);
				else path.removeAttribute('d');
			}
		}
		const rows = (wallet?.rows ?? []).slice(0, RECENT);
		const list = $('[data-ac-ledger]');
		if (list) setRows(list, rows.map(ledgerRowHtml).join(''));
		placeholder(
			list,
			$<HTMLElement>('[data-ac-ledger-empty]'),
			!wallet && !walletErr,
			rows.length,
			walletErr
				? `Wallet unavailable (${walletErr})`
				: 'No wallet activity yet',
		);
		void paintChart();
	};

	// The chart's code is fetched the first time a chart tab opens, never on
	// page load; it draws from the rows the activity list already holds.
	const paintChart = async () => {
		const host = $<HTMLElement>('[data-ac-chart]');
		const shown = tab;
		if (!host || shown === 'recent') return;
		const gen = ++chartGen;
		host.dataset['cur'] = shown;
		if (!wallet) {
			unchart?.();
			unchart = null;
			host.innerHTML = `<p class="ac-chart__none">${walletErr ? 'Wallet unavailable' : 'Loading…'}</p>`;
			return;
		}
		const { mountBalanceChart } = await deps.chart();
		if (disposed || gen !== chartGen || tab !== shown || !wallet) return;
		unchart?.();
		unchart = mountBalanceChart(host, wallet.rows, shown);
	};

	const selectTab = (next: typeof tab, focus = false) => {
		tab = next;
		for (const b of $$<HTMLButtonElement>('[data-ac-tab]')) {
			const on = b.dataset['acTab'] === next;
			b.setAttribute('aria-selected', String(on));
			b.tabIndex = on ? 0 : -1;
			if (on && focus) b.focus();
		}
		const list = $<HTMLElement>('[data-ac-panel="recent"]');
		const chart = $<HTMLElement>('[data-ac-panel="chart"]');
		if (list) list.hidden = next !== 'recent';
		if (chart) {
			chart.hidden = next === 'recent';
			if (next !== 'recent') chart.setAttribute('aria-labelledby', `ac-tab-${next}`);
		}
		if (next === 'recent') {
			chartGen++;
			unchart?.();
			unchart = null;
		} else void paintChart();
	};

	const onTabKey = (e: KeyboardEvent) => {
		const cur = (e.target as Element).closest<HTMLElement>('[data-ac-tab]');
		if (!cur) return;
		const tabs = $$<HTMLElement>('[data-ac-tab]');
		const i = tabs.indexOf(cur);
		const j =
			e.key === 'ArrowRight' ? (i + 1) % tabs.length
			: e.key === 'ArrowLeft' ? (i - 1 + tabs.length) % tabs.length
			: e.key === 'Home' ? 0
			: e.key === 'End' ? tabs.length - 1
			: -1;
		if (j < 0) return;
		e.preventDefault();
		selectTab(tabs[j]!.dataset['acTab'] as typeof tab, true);
	};

	const paintForum = () => {
		const lists = [
			['threads', threadRowHtml, 'No threads yet'],
			['replies', replyRowHtml, 'No replies yet'],
		] as const;
		for (const [kind, row, none] of lists) {
			const items = (forum?.[kind] ?? []) as never[];
			const list = $(`[data-ac-forum="${kind}"]`);
			if (list) setRows(list, items.map((x) => row(x)).join(''));
			placeholder(
				list,
				$<HTMLElement>(`[data-ac-forum-empty="${kind}"]`),
				!forum && !forumErr,
				items.length,
				forumErr && !forum ? 'Forum unavailable right now' : none,
			);
		}
	};

	const paintDevice = async () => {
		const nav = deps.nav() as Navigator & { deviceMemory?: number };
		for (const [k, v] of deviceRows(nav)) setText($(`[data-ac-device="${k}"]`), v);
		let ls = false;
		try {
			ls = typeof localStorage !== 'undefined';
		} catch {
			ls = false;
		}
		const caps: Record<string, boolean> = {
			sw: 'serviceWorker' in nav,
			ls,
			idb: typeof indexedDB !== 'undefined',
		};
		for (const el of $$<HTMLElement>('[data-ac-cap]'))
			el.dataset['on'] = String(caps[el.dataset['acCap'] ?? ''] ?? false);
		let usage = 0;
		let quota = 0;
		try {
			const est = await nav.storage?.estimate?.();
			usage = est?.usage ?? 0;
			quota = est?.quota ?? 0;
		} catch {
			/* unavailable */
		}
		let items = 0;
		try {
			items = localStorage.length;
		} catch {
			items = 0;
		}
		// A few MB of a 10 GB quota rounds to an empty bar that reads as
		// broken, so any use at all shows as a sliver.
		const pct =
			quota > 0 ? Math.min(100, Math.max(usage > 0 ? 1.5 : 0, (usage / quota) * 100)) : 0;
		const bar = $<HTMLElement>('[data-ac-storage-bar]');
		if (bar) bar.style.width = `${pct.toFixed(1)}%`;
		setText(
			$('[data-ac-storage]'),
			`${formatBytes(usage)} of ${quota ? formatBytes(quota) : DASH} · ${items} saved item${items === 1 ? '' : 's'}`,
		);
	};

	const loadWallet = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			walletErr = 'no session';
			return paintWallet();
		}
		try {
			const [balance, page] = await Promise.all([
				deps
					.get<unknown>('/api/v1/wallet/me/balance', token)
					.then((b) => GetBalanceResponseSchema.parse(b)),
				deps
					.get<unknown>('/api/v1/wallet/me/ledger?source_kinds=all&limit=100', token)
					.then((p) => LedgerPageSchema.parse(p))
					.catch(() => null),
			]);
			if (disposed || uid !== id) return;
			wallet = { user_id: id, balance, rows: page?.rows ?? wallet?.rows ?? [] };
			walletErr = null;
			try {
				localStorage.setItem(WALLET_CACHE, JSON.stringify(wallet));
			} catch {
				/* quota */
			}
		} catch (e) {
			walletErr = e instanceof Error ? e.message : 'failed';
		}
		paintWallet();
	};

	const loadForum = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			forumErr = 'no session';
			return paintForum();
		}
		try {
			const posts = await deps.forum(id, token);
			if (disposed || uid !== id) return;
			forum = { user_id: id, ...posts };
			forumErr = null;
			try {
				localStorage.setItem(FORUM_CACHE, JSON.stringify(forum));
			} catch {
				/* quota */
			}
		} catch (e) {
			forumErr = e instanceof Error ? e.message : 'failed';
		}
		paintForum();
	};

	// The last answer paints at once, so a member's own threads are a click
	// away before the network has said anything.
	const seedFromCache = (id: string) => {
		const w = readJson<WalletSnap>(WALLET_CACHE);
		if (w?.user_id === id) wallet = w;
		const f = readJson<ForumSnap>(FORUM_CACHE);
		if (f?.user_id === id) forum = f;
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			wallet = null;
			forum = null;
			setView('unauthenticated');
			return;
		}
		setView('ready');
		paintProfile();
		if (uid === id) return;
		uid = id;
		seedFromCache(id);
		paintWallet();
		paintForum();
		void loadWallet(id);
		void loadForum(id);
	};

	const onClick = (e: MouseEvent) => {
		const t = (e.target as Element).closest<HTMLElement>('[data-ac-tab]');
		if (t) return selectTab(t.dataset['acTab'] as typeof tab);
		const btn = (e.target as Element).closest<HTMLButtonElement>(
			'[data-ac-clear]',
		);
		if (!btn) return;
		// Two presses: this signs the visitor out and wipes every cache.
		if (!btn.hasAttribute('data-armed')) {
			btn.toggleAttribute('data-armed', true);
			btn.textContent = 'Press again to clear';
			window.clearTimeout(armTimer);
			armTimer = window.setTimeout(() => {
				btn.removeAttribute('data-armed');
				btn.textContent = 'Clear local data';
			}, 4000);
			return;
		}
		window.clearTimeout(armTimer);
		btn.disabled = true;
		btn.textContent = 'Clearing…';
		void deps.clear().then(() => window.location.assign('/'));
	};
	root.addEventListener('click', onClick);
	root.addEventListener('keydown', onTabKey);

	const early = $auth.get();
	if (early.tone === 'auth' && early.id) {
		seedFromCache(early.id);
		paintProfile();
		paintWallet();
		paintForum();
	}
	void paintDevice();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('keydown', onTabKey);
		unchart?.();
		window.clearTimeout(armTimer);
		off?.();
	};
}
