import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { listen, placeholder, scheduler, setHtml, setRows, clock } from './binder';
import {
	argoService as as,
	diffLines,
	fetchAppEvents,
	fetchClusterHealth,
	fetchManagedResources,
	fetchResourceTree,
	isAutoSynced,
	prettyManifest,
	type CardFilter,
	type ClusterHealth,
} from './argoService';
import { fetchIndexedLogs } from './clickhouseService';
import {
	APP_LOG_LIMIT,
	APP_LOG_MINUTES,
	DASH,
	HEALTH_TILES,
	TILES,
	appCounts,
	appRowHtml,
	diffHtml,
	eventsHtml,
	historyHtml,
	healthTileValues,
	historyOf,
	logsHtml,
	resourcesHtml,
	sortApps,
	summaryHtml,
	tileValues,
	trimDiff,
} from './argoView';
import { ago } from './clickhouseView';
import { sessionToken } from './sessionFetch';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';
type Tab = 'summary' | 'resources' | 'events' | 'diff' | 'history' | 'logs';

// Tokens last an hour and the service polls every 30s with the one it holds.
const TOKEN_REFRESH_MS = 5 * 60_000;
const HEALTH_POLL_MS = 60_000;

export interface ArgoDeps {
	health: (token: string) => Promise<ClusterHealth | null>;
	logs: typeof fetchIndexedLogs;
}

const liveDeps: ArgoDeps = {
	health: (t) => fetchClusterHealth(t),
	logs: fetchIndexedLogs,
};

export function bindArgo(
	root: HTMLElement,
	boot: () => Promise<void> = initSupa,
	token: () => Promise<string | null> = sessionToken,
	deps: ArgoDeps = liveDeps,
): () => void {
	// The page column is its own stacking context below the site header, so
	// the drawer and its scrim live on <body> while the page is bound.
	const drawerEl = root.querySelector<HTMLElement>('[data-ar-drawer]');
	const scrimEl = root.querySelector<HTMLElement>('[data-ar-scrim]');
	const layers = [scrimEl, drawerEl].filter((e): e is HTMLElement => !!e);
	document.body.append(...layers);

	const $ = <T extends Element>(s: string) =>
		root.querySelector<T>(s) ?? drawerEl?.querySelector<T>(s) ?? null;
	const $$ = <T extends Element>(s: string) => [
		...root.querySelectorAll<T>(s),
		...(drawerEl?.querySelectorAll<T>(s) ?? []),
	];

	let uid: string | null = null;
	let tab: Tab = 'summary';
	let paneFor = '';
	let armedRollback: number | null = null;
	let disposed = false;

	const view = (): View => {
		const s = as.$authState.get();
		return s === 'authenticated' ? 'ready' : s;
	};

	const paintView = () => {
		const v = view();
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['arView'] = v;
		const err = as.$error.get();
		const label = $<HTMLElement>('[data-ar-updated]');
		if (label) {
			label.style.color = err ? 'var(--kbve-status-critical)' : '';
			label.title = err ?? '';
			const at = as.$lastUpdated.get();
			const text = err
				? at
					? `Fetch failed, from ${ago(at.getTime(), Date.now())}`
					: 'Fetch failed'
				: as.$fromCache.get()
					? 'Cached'
					: at
						? `Updated ${clock(at)}`
						: DASH;
			if (label.textContent !== text) label.textContent = text;
		}
		const btn = $<HTMLButtonElement>('[data-ar-refresh]');
		if (btn) {
			btn.disabled = v !== 'ready';
			btn.toggleAttribute(
				'data-busy',
				as.$loading.get() && !!as.$lastUpdated.get(),
			);
		}
	};

	const loaded = () => as.$lastUpdated.get() !== null;

	let healthBusy = false;
	const paintHealth = (h: ClusterHealth | null) => {
		const vals = healthTileValues(h);
		for (const t of HEALTH_TILES) {
			const el = $<HTMLElement>(`[data-ar-health-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			const v = el.querySelector('[data-v]');
			if (v && v.textContent !== vals[t.id].value) v.textContent = vals[t.id].value;
		}
		const box = $<HTMLElement>('[data-ar-health]');
		if (box) box.title = h ? '' : 'Cluster metrics unavailable';
	};
	const loadHealth = async () => {
		const t = as.$accessToken.get();
		if (!t || healthBusy || view() !== 'ready') return;
		healthBusy = true;
		try {
			const h = await deps.health(t).catch(() => null);
			if (!disposed) paintHealth(h);
		} finally {
			healthBusy = false;
		}
	};

	const paintList = () => {
		const all = as.$appSummaries.get();
		const has = loaded();
		const vals = tileValues(has ? all : null);
		for (const t of TILES) {
			const el = $<HTMLElement>(`[data-ar-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			const v = el.querySelector('[data-v]');
			if (v && v.textContent !== vals[t.id].value)
				v.textContent = vals[t.id].value;
		}
		const counts = appCounts(all);
		const filter = as.$cardFilter.get();
		for (const b of $$<HTMLButtonElement>('[data-ar-filter]')) {
			const id = b.dataset['arFilter'] as CardFilter;
			b.setAttribute('aria-pressed', String(id === filter));
			const c = b.querySelector('[data-ar-count]');
			const text = has ? String(counts[id]) : DASH;
			if (c && c.textContent !== text) c.textContent = text;
		}
		const rows = sortApps(as.$filteredSummaries.get());
		const list = $('[data-ar-apps]');
		const now = Date.now();
		if (list) setRows(list, rows.map((r) => appRowHtml(r, now)).join(''));
		const err = as.$error.get();
		placeholder(
			list,
			$<HTMLElement>('[data-ar-apps-empty]'),
			!has && !err,
			rows.length,
			!has
				? (err ?? '')
				: as.$cardSearch.get() || filter !== 'all'
					? 'No applications match'
					: 'No applications',
		);
	};

	const drawer = () => drawerEl;
	const pane = () => $<HTMLElement>('[data-ar-pane]');

	const paintDrawerHead = () => {
		const name = as.$expandedApp.get();
		const d = drawer();
		if (!d) return;
		d.hidden = !name;
		if (scrimEl) scrimEl.hidden = !name;
		document.documentElement.toggleAttribute('data-ar-drawer-open', !!name);
		if (!name) return;
		const s = as.$appSummaries.get().find((a) => a.name === name);
		const title = d.querySelector('[data-ar-drawer-title]');
		if (title && title.textContent !== name) title.textContent = name;
		const sub = d.querySelector<HTMLElement>('[data-ar-drawer-sub]');
		if (sub) {
			const text = s
				? `${s.health?.status ?? 'Unknown'} · ${s.sync?.status ?? 'Unknown'}`
				: '';
			if (sub.textContent !== text) sub.textContent = text;
		}
		for (const b of $$<HTMLButtonElement>('[data-ar-tab]'))
			b.setAttribute('aria-selected', String(b.dataset['arTab'] === tab));
		const busy = as.$actionBusy.get();
		for (const b of $$<HTMLButtonElement>('[data-ar-action]')) {
			b.disabled = !!busy;
			b.toggleAttribute(
				'data-busy',
				busy === `${name}:${b.dataset['arAction']}`,
			);
		}
		const msg = d.querySelector<HTMLElement>('[data-ar-action-msg]');
		if (msg) {
			const err = as.$actionError.get();
			const text = err ?? as.$actionMsg.get() ?? '';
			msg.dataset['tone'] = err ? 'crit' : 'ok';
			if (msg.textContent !== text) msg.textContent = text;
		}
	};

	// Tabs that read live state fetch on open; summary and history come from
	// the list the service already holds.
	const fillPane = async (force = false) => {
		const name = as.$expandedApp.get();
		const p = pane();
		if (!name || !p) return;
		const key = `${name}:${tab}`;
		if (!force && paneFor === key && tab !== 'summary' && tab !== 'history')
			return;
		paneFor = key;
		const s = as.$appSummaries.get().find((a) => a.name === name);
		if (tab === 'summary') {
			setHtml(p, s ? summaryHtml(s) : '');
			return;
		}
		if (tab === 'history') {
			const app = as.$applications.get().find((a) => a.metadata.name === name);
			setHtml(p, historyHtml(historyOf(app), Date.now(), isAutoSynced(app)));
			armedRollback = null;
			return;
		}
		if (tab === 'logs' && !s?.namespace) {
			setHtml(p, '<p class="ar-empty">This application has no destination namespace</p>');
			return;
		}
		const t = as.$accessToken.get();
		if (!t) return;
		setHtml(p, '<p class="ar-empty">Loading…</p>');
		try {
			let html = '';
			if (tab === 'logs' && s?.namespace)
				html = logsHtml(
					await deps.logs(t, {
						namespace: s.namespace,
						minutes: APP_LOG_MINUTES,
						limit: APP_LOG_LIMIT,
					}),
					s.namespace,
				);
			else if (tab === 'resources')
				html = resourcesHtml((await fetchResourceTree(t, name)).nodes ?? []);
			else if (tab === 'events')
				html = eventsHtml(await fetchAppEvents(t, name));
			else {
				const managed = await fetchManagedResources(t, name);
				html = diffHtml(
					managed
						.map((m) => ({
							title: `${m.kind} ${m.namespace ? `${m.namespace}/` : ''}${m.name}`,
							lines: trimDiff(
								diffLines(
									prettyManifest(m.normalizedLiveState ?? m.liveState),
									prettyManifest(m.predictedLiveState ?? m.targetState),
								),
							),
						}))
						.filter((b) => b.lines.some((l) => l.op !== 'context')),
				);
			}
			if (paneFor === key && !disposed) setHtml(p, html);
		} catch (e) {
			if (paneFor === key && !disposed)
				setHtml(
					p,
					`<p class="ar-empty" data-tone="crit">${
						e instanceof Error
							? e.message.replace(/[<>&]/g, '')
							: 'Failed to load'
					}</p>`,
				);
		}
	};

	const open = (name: string | null) => {
		if (name === as.$expandedApp.get()) return;
		as.$actionError.set(null);
		as.$actionMsg.set(null);
		as.$expandedApp.set(name);
		tab = 'summary';
		paneFor = '';
		armedRollback = null;
		if (name) void fillPane();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const app = t.closest<HTMLElement>('[data-ar-app]');
		if (app) return open(app.dataset['arApp'] ?? null);
		if (t.closest('[data-ar-close]')) return open(null);
		const tb = t.closest<HTMLElement>('[data-ar-tab]');
		if (tb) {
			tab = tb.dataset['arTab'] as Tab;
			paintDrawerHead();
			return void fillPane();
		}
		const f = t.closest<HTMLElement>('[data-ar-filter]');
		if (f) return as.setCardFilter(f.dataset['arFilter'] as CardFilter);
		if (t.closest('[data-ar-refresh]'))
			return started ? as.refresh() : void start();
		const name = as.$expandedApp.get();
		const act = t.closest<HTMLElement>('[data-ar-action]');
		if (act && name) {
			if (act.dataset['arAction'] === 'sync') void as.syncApp(name);
			else void as.hardRefreshApp(name);
			return;
		}
		const rb = t.closest<HTMLButtonElement>('[data-ar-rollback]');
		if (rb && name) {
			const id = Number(rb.dataset['arRollback']);
			// Two presses: a rollback rewrites what runs in the cluster.
			if (armedRollback !== id) {
				for (const b of $$<HTMLButtonElement>('[data-ar-rollback]'))
					b.textContent = 'Roll back';
				armedRollback = id;
				rb.textContent = `Confirm roll back to #${id}`;
				rb.dataset['tone'] = 'crit';
				return;
			}
			armedRollback = null;
			void as.rollbackApp(name, id);
		}
	};
	const onInput = (e: Event) => {
		const t = e.target as HTMLInputElement;
		if (t.matches('[data-ar-search]')) as.setCardSearch(t.value);
	};
	const onKey = (e: KeyboardEvent) => {
		if (e.key === 'Escape' && as.$expandedApp.get()) open(null);
	};
	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);
	for (const l of layers) l.addEventListener('click', onClick);
	document.addEventListener('keydown', onKey);

	const syncToken = async (): Promise<boolean> => {
		const t = await token();
		if (disposed) return false;
		if (!t) {
			as.$error.set('Could not read your session');
			return false;
		}
		as.$accessToken.set(t);
		return true;
	};

	// A first token that could not be read is asked for again on the timer.
	let started = false;
	const start = async () => {
		if (started || !uid || !(await syncToken()) || started || !uid) return;
		started = true;
		void as.loadCacheAndFetch();
		void loadHealth();
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			started = false;
			as.stopAutoRefresh();
			as.$accessToken.set(null);
			as.$authState.set('unauthenticated');
			return;
		}
		if (uid === id) return;
		uid = id;
		if (as.$authState.get() !== 'forbidden') as.$authState.set('authenticated');
		started = false;
		void start();
	};

	const unsubs = [
		listen(
			[as.$authState, as.$loading, as.$error, as.$lastUpdated, as.$fromCache],
			scheduler(paintView),
		),
		listen(
			[
				as.$appSummaries,
				as.$filteredSummaries,
				as.$cardFilter,
				as.$lastUpdated,
				as.$error,
			],
			scheduler(paintList),
		),
		listen(
			[
				as.$expandedApp,
				as.$appSummaries,
				as.$actionBusy,
				as.$actionError,
				as.$actionMsg,
			],
			scheduler(paintDrawerHead),
		),
		as.$applications.listen(() => {
			if (tab === 'summary' || tab === 'history') void fillPane(true);
		}),
	];

	paintView();
	paintList();
	paintDrawerHead();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const tokenTimer = window.setInterval(() => {
		if (uid) void (started ? syncToken() : start());
	}, TOKEN_REFRESH_MS);

	const healthTimer = window.setInterval(() => {
		if (started && document.visibilityState === 'visible') void loadHealth();
	}, HEALTH_POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('input', onInput);
		document.removeEventListener('keydown', onKey);
		for (const l of layers) {
			l.removeEventListener('click', onClick);
			l.hidden = true;
			root.append(l);
		}
		unsubs.forEach((u) => u());
		off?.();
		window.clearInterval(tokenTimer);
		window.clearInterval(healthTimer);
		as.stopAutoRefresh();
		document.documentElement.removeAttribute('data-ar-drawer-open');
	};
}
