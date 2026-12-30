import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { placeholder, setHtml, setRows, finder, setText, clock } from './binder';
import { esc } from './html';
import { sessionToken } from './sessionFetch';
import {
	DASH,
	TENANTS,
	age,
	eventRowHtml,
	filterServers,
	healthHtml,
	playerRowHtml,
	serverCounts,
	serverRowHtml,
	stats,
	toFleet,
	type InstanceEvent,
	type RawFleet,
	type RawHealth,
	type RawPlayers,
	type ServerFilter,
	type TenantId,
} from './rowsView';

const POLL_MS = 30_000;
const TIMEOUT_MS = 15_000;
const EVENT_LIMIT = 20;
export const ROWS_CACHE = 'cache:rows:system';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';
type Part = 'health' | 'fleet' | 'players' | 'events';

export class HttpError extends Error {
	constructor(public status: number) {
		super(`HTTP ${status}`);
	}
}

async function get<T>(path: string, token: string): Promise<T> {
	const res = await fetch(`${DASH_PROXY_BASE}${path}`, {
		headers: { Authorization: `Bearer ${token}` },
		signal: AbortSignal.timeout(TIMEOUT_MS),
	});
	if (!res.ok) throw new HttpError(res.status);
	return (await res.json()) as T;
}

export interface RowsDeps {
	token: () => Promise<string | null>;
	get: <T>(path: string, token: string) => Promise<T>;
}

const liveDeps: RowsDeps = { token: sessionToken, get };

interface Snap {
	user_id: string;
	tenant: TenantId;
	at: number;
	health: RawHealth | null;
	fleet: RawFleet | null;
	players: RawPlayers | null;
	events: InstanceEvent[] | null;
}

function reason(e: unknown): string {
	if (e instanceof HttpError) {
		if (e.status === 401) return 'Session rejected, sign in again';
		if (e.status === 404) return 'Unknown ROWS tenant';
		if (e.status === 502) return 'ROWS backend unreachable';
		if (e.status === 503) return 'ROWS proxy not configured';
		if (e.status === 504) return 'ROWS timed out';
	}
	return e instanceof Error ? e.message : 'Failed to load';
}

export function bindRows(
	root: HTMLElement,
	deps: RowsDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const $$ = <T extends Element>(s: string) => Array.from(root.querySelectorAll<T>(s));

	let view: View = 'loading';
	let tenant: TenantId = TENANTS[0].id;
	let filter: ServerFilter = 'all';
	let snap: Snap | null = null;
	let fromCache = false;
	let failed: Partial<Record<Part, string>> = {};
	let busy = false;
	let uid: string | null = null;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['rwView'] = v;
	};

	const readCache = (id: string): Snap | null => {
		try {
			const s = JSON.parse(localStorage.getItem(ROWS_CACHE) || 'null') as Snap | null;
			return s?.user_id === id && s.tenant === tenant ? s : null;
		} catch {
			return null;
		}
	};

	const writeCache = (s: Snap) => {
		try {
			localStorage.setItem(ROWS_CACHE, JSON.stringify(s));
		} catch {
			/* quota */
		}
	};

	const paintToolbar = () => {
		const errs = Object.values(failed);
		const label = $<HTMLElement>('[data-rw-updated]');
		if (label) {
			label.dataset['tone'] = errs.length ? 'crit' : '';
			label.title = errs.join('; ');
			setText(
				label,
				errs.length === 4
					? 'Fetch failed'
					: fromCache
						? 'Cached'
						: snap
							? `Updated ${clock(snap.at)}${errs.length ? ` except ${Object.keys(failed).join(', ')}` : ''}`
							: DASH,
			);
		}
		const btn = $<HTMLButtonElement>('[data-rw-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			setText(btn, busy ? 'Refreshing…' : 'Refresh');
		}
		for (const b of $$<HTMLButtonElement>('[data-rw-tenant]'))
			b.setAttribute('aria-pressed', String(b.dataset['rwTenant'] === tenant));
	};

	const paintHealth = () => {
		const box = $<HTMLElement>('[data-rw-health]');
		if (!box) return;
		if (snap?.health && !failed.health) setHtml(box, healthHtml(snap.health));
		else
			setHtml(
				box,
				`<p class="rw-muted">${failed.health ? `Health check did not answer: ${esc(failed.health)}.` : 'Checking ROWS…'}</p>`,
			);
	};

	const paintStats = () => {
		const fleet = snap?.fleet ? toFleet(snap.fleet) : null;
		const s = stats(fleet, snap?.players ?? null);
		for (const k of ['servers', 'allocated', 'ready', 'players'] as const) {
			setText($(`[data-rw-stat="${k}"]`), s[k]);
			setText($(`[data-rw-stat-note="${k}"]`), s[`${k}Note`]);
		}
	};

	const paintServers = () => {
		const fleet = snap?.fleet ? toFleet(snap.fleet) : null;
		const servers = fleet?.servers ?? [];
		const counts = serverCounts(servers);
		for (const b of $$<HTMLButtonElement>('[data-rw-filter]')) {
			const id = b.dataset['rwFilter'] as ServerFilter;
			b.setAttribute('aria-pressed', String(id === filter));
			setText(b.querySelector('[data-rw-count]'), fleet ? String(counts[id]) : '');
		}
		const rows = filterServers(servers, filter);
		const list = $('[data-rw-servers]');
		if (list) setRows(list, rows.map(serverRowHtml).join(''));
		const err = fleet?.error ?? failed.fleet ?? null;
		placeholder(
			list,
			$<HTMLElement>('[data-rw-servers-empty]'),
			!fleet && !err,
			rows.length,
			err
				? `Fleet unavailable: ${err}`
				: filter !== 'all'
					? 'No servers in this state.'
					: 'The fleet has no game servers.',
		);
	};

	const paintSide = () => {
		const players = snap?.players?.players ?? [];
		const pl = $('[data-rw-players]');
		if (pl) setRows(pl, players.map(playerRowHtml).join(''));
		placeholder(
			pl,
			$<HTMLElement>('[data-rw-players-empty]'),
			!snap?.players && !failed.players,
			players.length,
			snap?.players ? 'Nobody is in the world right now.' : `Players unavailable: ${failed.players ?? ''}`,
		);
		const events = snap?.events ?? [];
		const ev = $('[data-rw-events]');
		if (ev) setRows(ev, events.map(eventRowHtml).join(''));
		placeholder(
			ev,
			$<HTMLElement>('[data-rw-events-empty]'),
			!snap?.events && !failed.events,
			events.length,
			snap?.events
				? 'No instance events since ROWS last started.'
				: `Instance log unavailable: ${failed.events ?? ''}`,
		);
	};

	const paintError = () => {
		const box = $<HTMLElement>('[data-rw-error]');
		if (!box) return;
		const all = Object.keys(failed).length === 4;
		box.hidden = !all;
		setText(
			$('[data-rw-error-text]'),
			all ? `ROWS did not answer (${Object.values(failed)[0]}).${snap ? ` Showing the copy saved ${age((Date.now() - snap.at) / 1000)} ago.` : ''}` : '',
		);
	};

	const paint = () => {
		paintToolbar();
		paintHealth();
		paintStats();
		paintServers();
		paintSide();
		paintError();
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		const id = uid;
		const t = tenant;
		busy = true;
		paintToolbar();
		try {
			const token = await deps.token();
			if (disposed || uid !== id || tenant !== t) return;
			if (!token) {
				failed = { health: 'no session', fleet: 'no session', players: 'no session', events: 'no session' };
				return;
			}
			const base = `/dashboard/chuckrpg/proxy/${encodeURIComponent(t)}/api/System`;
			const [health, fleet, players, events] = await Promise.allSettled([
				deps.get<RawHealth>(`${base}/Health`, token),
				deps.get<RawFleet>(`${base}/FleetStatus`, token),
				deps.get<RawPlayers>(`${base}/ActivePlayers`, token),
				deps.get<{ events?: InstanceEvent[] }>(`${base}/InstanceLog?limit=${EVENT_LIMIT}`, token),
			]);
			if (disposed || uid !== id || tenant !== t) return;
			const results = { health, fleet, players, events };
			// The proxy gates every path on the same staff check, so one 403 is the answer for all.
			if (
				Object.values(results).some(
					(r) => r.status === 'rejected' && r.reason instanceof HttpError && r.reason.status === 403,
				)
			) {
				setView('forbidden');
				return;
			}
			failed = {};
			for (const [k, r] of Object.entries(results))
				if (r.status === 'rejected') failed[k as Part] = reason(r.reason);
			if (Object.keys(failed).length === 4) return;
			const prev = snap?.tenant === t ? snap : null;
			const ok = <T>(r: PromiseSettledResult<T>, keep: T | null) =>
				r.status === 'fulfilled' ? r.value : keep;
			snap = {
				user_id: id,
				tenant: t,
				at: Date.now(),
				health: ok(health, prev?.health ?? null),
				fleet: ok(fleet, prev?.fleet ?? null),
				players: ok(players, prev?.players ?? null),
				events:
					events.status === 'fulfilled'
						? (events.value?.events ?? [])
						: (prev?.events ?? null),
			};
			fromCache = false;
			writeCache(snap);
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
			failed = {};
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
		const f = t.closest<HTMLElement>('[data-rw-filter]');
		if (f) {
			filter = f.dataset['rwFilter'] as ServerFilter;
			return paintServers();
		}
		const tb = t.closest<HTMLElement>('[data-rw-tenant]');
		if (tb && tb.dataset['rwTenant'] !== tenant) {
			tenant = tb.dataset['rwTenant'] as TenantId;
			snap = uid ? readCache(uid) : null;
			fromCache = !!snap;
			failed = {};
			busy = false;
			paint();
			return void load();
		}
		if (t.closest('[data-rw-refresh]') || t.closest('[data-rw-retry]')) void load();
	};
	root.addEventListener('click', onClick);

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
		off?.();
		window.clearInterval(timer);
	};
}
