import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { countTo, setFigure } from './countUp';
import {
	TelemetryAuthError,
	fetchEvents,
	fetchGroups,
	fetchPerf,
	fetchPerfByRenderer,
	fetchProduct,
	fetchRecent,
} from './telemetryService';
import {
	DASH,
	eventHtml,
	framesHtml,
	gameEventsHtml,
	productsFor,
	recentHtml,
	renderersHtml,
	type Product,
	hoursOf,
	issueRowsHtml,
	readFilters,
	shapeIssues,
	shapeVitals,
	vitalsHtml,
	writeFilters,
	type Filters,
	type RangeId,
} from './telemetryView';
import type {
	ClientErrorEvent,
	ClientErrorGroup,
	ClientPerfRow,
	ClientProductRow,
	ClientRecentEvent,
} from '@kbve/proto/clickhouse-schema';
import { esc } from './html';
import { sessionToken } from './sessionFetch';
import { finder, setText } from './binder';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';
type Part = 'issues' | 'vitals' | 'game';

const POLL_MS = 120_000;

export interface TelemetryDeps {
	token: () => Promise<string | null>;
	groups: typeof fetchGroups;
	perf: typeof fetchPerf;
	events: typeof fetchEvents;
	renderers: typeof fetchPerfByRenderer;
	product: typeof fetchProduct;
	recent: typeof fetchRecent;
	now: () => number;
}

const liveDeps: TelemetryDeps = {
	token: sessionToken,
	groups: fetchGroups,
	perf: fetchPerf,
	events: fetchEvents,
	renderers: fetchPerfByRenderer,
	product: fetchProduct,
	recent: fetchRecent,
	now: () => Date.now(),
};

export function bindTelemetry(
	root: HTMLElement,
	deps: TelemetryDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let filters: Filters = readFilters(location.search);
	let uid: string | null = null;
	let disposed = false;
	let groups: ClientErrorGroup[] | null = null;
	let perf: ClientPerfRow[] | null = null;
	let renderers: ClientPerfRow[] | null = null;
	let gameEvents: ClientProductRow[] | null = null;
	const recent = new Map<string, ClientRecentEvent[]>();
	let updated: number | null = null;
	const events = new Map<string, ClientErrorEvent[]>();
	const eventAt = new Map<string, number>();
	const detailErrors = new Map<string, string>();
	const busy: Record<Part, boolean> = { issues: false, vitals: false, game: false };
	const errors: Record<Part, string | null> = { issues: null, vitals: null, game: null };
	const inflight: Partial<Record<Part, AbortController>> = {};
	let detailCtl: AbortController | null = null;

	const setView = (v: View) => {
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['telView'] = v;
	};

	const setState = (part: Part, empty: boolean, has: boolean) => {
		root.querySelectorAll<HTMLElement>(`[data-tel-part="${part}"]`).forEach((el) => {
			el.dataset['state'] = errors[part] ? 'error' : !has ? 'loading' : empty ? 'empty' : 'full';
			el.toggleAttribute('data-busy', busy[part]);
			setText(el.querySelector('[data-tel-error]'), errors[part] ?? '');
		});
	};

	const products = (): Product[] =>
		productsFor([...(groups ?? []).map((g) => g.project), ...(perf ?? []).map((p) => p.project)]);
	const product = (): Product => products().find((p) => p.id === filters.product) ?? products()[0];

	const paintControls = () => {
		root.querySelectorAll<HTMLElement>('[data-tel-range]').forEach((b) =>
			b.setAttribute('aria-pressed', String(b.dataset['telRange'] === filters.range)),
		);
		const pick = $<HTMLElement>('[data-tel-projects]');
		if (pick) {
			const current = product().id;
			const html = products()
				.map((p) => `<button type="button" class="chx-seg__btn" data-tel-product="${esc(p.id)}" aria-pressed="${p.id === current}">${esc(p.label)}</button>`)
				.join('');
			if (pick.innerHTML !== html) pick.innerHTML = html;
		}
		root.toggleAttribute('data-game', !!product().game);
		const refresh = $<HTMLButtonElement>('[data-tel-refresh]');
		if (refresh) {
			const any = busy.issues || busy.vitals || busy.game;
			refresh.disabled = !uid || any;
			refresh.toggleAttribute('data-busy', any);
		}
		setText(
			$('[data-tel-updated]'),
			updated
				? `Updated ${new Date(updated).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}`
				: DASH,
		);
	};

	const tile = (id: string, v: number | null) => {
		const el = $(`[data-tel-tile="${id}"] [data-v]`);
		if (errors.issues) setFigure(el, DASH);
		else if (v !== null) countTo(el, v);
	};

	const paintDetail = () => {
		const fp = filters.open;
		root.querySelectorAll<HTMLElement>('[data-tel-detail]').forEach((d) => {
			if (d.dataset['telDetail'] !== fp) d.innerHTML = '';
		});
		if (!fp) return;
		const box = $<HTMLElement>(`[data-tel-detail="${CSS.escape(fp)}"]`);
		if (!box) return;
		const list = events.get(fp);
		box.innerHTML = list
			? eventHtml(list, eventAt.get(fp) ?? 0, deps.now())
			: `<p class="tel-muted">${esc(detailErrors.get(`events:${fp}`) ?? 'Loading the events behind this issue…')}</p>`;
	};

	const paintIssues = () => {
		const now = deps.now();
		const issues = groups ? shapeIssues(groups, hoursOf(filters.range), now, product().projects) : null;
		const list = $<HTMLElement>('[data-tel-issues]');
		if (list && issues) list.innerHTML = issueRowsHtml(issues, filters.open, now);
		tile('events', issues ? issues.reduce((n, i) => n + i.count, 0) : null);
		tile('issues', issues ? issues.length : null);
		tile('new', issues ? issues.filter((i) => i.isNew).length : null);
		tile('sessions', issues ? Math.max(0, ...issues.map((i) => i.hit)) : null);
		setText($('[data-tel-issues-count]'), issues ? `${issues.length} ${issues.length === 1 ? 'issue' : 'issues'}` : '');
		setState('issues', !issues?.length, issues !== null);
		paintDetail();
	};

	const paintVitals = () => {
		const vitals = perf ? shapeVitals(perf, product().projects) : null;
		const list = $<HTMLElement>('[data-tel-vitals]');
		if (list && vitals) list.innerHTML = vitalsHtml(vitals);
		setState('vitals', !vitals?.length, vitals !== null);
	};

	const paintRecent = () => {
		root.querySelectorAll<HTMLElement>('[data-tel-recent]').forEach((d) => {
			const name = d.dataset['telRecent'] ?? '';
			if (name !== filters.event) d.innerHTML = '';
			else {
				const rows = recent.get(name);
				d.innerHTML = rows
					? recentHtml(rows, deps.now())
					: `<p class="tel-muted">${esc(detailErrors.get(`recent:${name}`) ?? 'Loading the newest of these…')}</p>`;
			}
		});
	};

	const paintGame = () => {
		const game = product().game;
		const now = deps.now();
		if (!game) return;
		const frames = $<HTMLElement>('[data-tel-frames]');
		const framesHtmlStr = perf ? framesHtml(perf, game) : '';
		if (frames) frames.innerHTML = framesHtmlStr;
		const rend = $<HTMLElement>('[data-tel-renderers]');
		const rendHtml = renderers ? renderersHtml(renderers, game) : '';
		if (rend) {
			rend.innerHTML = rendHtml;
			rend.hidden = !rendHtml;
		}
		const list = $<HTMLElement>('[data-tel-gevents]');
		const evHtml = gameEvents ? gameEventsHtml(gameEvents, game, filters.event, now) : '';
		if (list) list.innerHTML = evHtml;
		root.querySelectorAll<HTMLElement>('[data-tel-part="game"]').forEach((el) => {
			const has = perf !== null && gameEvents !== null;
			const empty = el.hasAttribute('data-tel-frames-panel') ? !framesHtmlStr : !evHtml;
			el.dataset['state'] = errors.game ? 'error' : !has ? 'loading' : empty ? 'empty' : 'full';
			el.toggleAttribute('data-busy', busy.game);
			setText(el.querySelector('[data-tel-error]'), errors.game ?? '');
		});
		paintRecent();
	};

	const run = async <T>(part: Part, work: (t: string, s: AbortSignal) => Promise<T>, done: (v: T) => void) => {
		inflight[part]?.abort();
		const ctl = new AbortController();
		inflight[part] = ctl;
		busy[part] = true;
		errors[part] = null;
		paintControls();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const v = await work(token, ctl.signal);
			if (ctl.signal.aborted || disposed) return;
			done(v);
			updated = deps.now();
		} catch (e) {
			if (ctl.signal.aborted || disposed) return;
			if (e instanceof TelemetryAuthError)
				return setView(e.status === 401 ? 'unauthenticated' : 'forbidden');
			errors[part] = e instanceof Error ? e.message : 'Query failed';
		} finally {
			if (inflight[part] === ctl) {
				busy[part] = false;
				delete inflight[part];
			}
			if (!disposed) {
				if (part === 'issues') paintIssues();
				else if (part === 'game') paintGame();
				else {
					paintVitals();
					paintGame();
				}
				paintControls();
			}
		}
	};

	const loadIssues = () =>
		run<ClientErrorGroup[]>('issues', (t, s) => deps.groups(t, hoursOf(filters.range), s), (rows) => (groups = rows));
	const loadVitals = () =>
		run<ClientPerfRow[]>('vitals', (t, s) => deps.perf(t, hoursOf(filters.range), s), (rows) => (perf = rows));

	const loadGame = () => {
		const game = product().game;
		if (!game) return Promise.resolve();
		const h = hoursOf(filters.range);
		return run<{ r: ClientPerfRow[]; e: ClientProductRow[] }>(
			'game',
			async (t, s) => {
				const [r, e] = await Promise.all([deps.renderers(t, h, game, s), deps.product(t, h, game, s)]);
				return { r, e };
			},
			({ r, e }) => {
				renderers = r;
				gameEvents = e;
			},
		);
	};

	const loadRecent = async (name: string) => {
		const game = product().game;
		if (!game || recent.has(name)) return paintRecent();
		detailErrors.delete(`recent:${name}`);
		paintRecent();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const rows = await deps.recent(token, game, name, hoursOf(filters.range));
			if (disposed) return;
			recent.set(name, rows);
		} catch (e) {
			detailErrors.set(`recent:${name}`, `Could not load these (${e instanceof Error ? e.message : 'failed'}).`);
		} finally {
			if (!disposed) paintRecent();
		}
	};

	const loadEvents = async (fp: string) => {
		detailCtl?.abort();
		const ctl = new AbortController();
		detailCtl = ctl;
		const project = groups?.find((g) => g.fingerprint === fp)?.project ?? '';
		detailErrors.delete(`events:${fp}`);
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const rows = await deps.events(token, fp, project, ctl.signal);
			if (ctl.signal.aborted || disposed) return;
			events.set(fp, rows);
		} catch (e) {
			if (ctl.signal.aborted || disposed) return;
			detailErrors.set(`events:${fp}`, `Could not load the events (${e instanceof Error ? e.message : 'failed'}).`);
			if (e instanceof TelemetryAuthError) setView(e.status === 401 ? 'unauthenticated' : 'forbidden');
		} finally {
			if (!disposed && filters.open === fp) paintDetail();
		}
	};

	const loadAll = () => {
		if (!uid) return;
		void loadIssues();
		void loadVitals();
		void loadGame();
		if (filters.open && !events.has(filters.open)) void loadEvents(filters.open);
		if (filters.event) void loadRecent(filters.event);
	};

	const commit = (next: Partial<Filters>) => {
		filters = { ...filters, ...next };
		history.replaceState(history.state, '', `${location.pathname}${writeFilters(filters)}${location.hash}`);
		paintControls();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const range = t.closest<HTMLElement>('[data-tel-range]');
		if (range) {
			const id = range.dataset['telRange'] as RangeId;
			if (id !== filters.range) {
				commit({ range: id });
				groups = null;
				perf = null;
				renderers = null;
				gameEvents = null;
				recent.clear();
				paintIssues();
				paintVitals();
				paintGame();
				loadAll();
			}
			return;
		}
		const prod = t.closest<HTMLElement>('[data-tel-product]');
		if (prod) {
			const id = prod.dataset['telProduct'] ?? '';
			if (id === product().id) return;
			commit({ product: id, open: '', event: '' });
			renderers = null;
			gameEvents = null;
			recent.clear();
			paintIssues();
			paintVitals();
			paintGame();
			if (uid) void loadGame();
			return;
		}
		const ev = t.closest<HTMLElement>('[data-tel-event]');
		if (ev) {
			const name = ev.dataset['telEvent'] ?? '';
			commit({ event: name === filters.event ? '' : name });
			paintGame();
			if (filters.event) void loadRecent(filters.event);
			return;
		}
		const open = t.closest<HTMLElement>('[data-tel-open]');
		if (open) {
			const fp = open.dataset['telOpen'] ?? '';
			const next = fp === filters.open ? '' : fp;
			commit({ open: next });
			paintIssues();
			if (next && !events.has(next)) void loadEvents(next);
			return;
		}
		const step = t.closest<HTMLElement>('[data-tel-step]');
		if (step && filters.open) {
			const list = events.get(filters.open) ?? [];
			const at = (eventAt.get(filters.open) ?? 0) + Number(step.dataset['telStep']);
			eventAt.set(filters.open, Math.min(Math.max(at, 0), Math.max(list.length - 1, 0)));
			paintDetail();
			return;
		}
		if (t.closest('[data-tel-refresh]')) {
			events.clear();
			recent.clear();
			loadAll();
		}
	};
	root.addEventListener('click', onClick);

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			setView('unauthenticated');
			paintControls();
			return;
		}
		if (uid === id) return;
		uid = id;
		if (root.dataset['telView'] !== 'forbidden') setView('ready');
		loadAll();
	};

	paintControls();
	setState('issues', false, false);
	setState('vitals', false, false);
	paintGame();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && uid && root.dataset['telView'] === 'ready') {
			void loadIssues();
			void loadVitals();
			void loadGame();
		}
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		window.clearInterval(timer);
		for (const c of Object.values(inflight)) c?.abort();
		detailCtl?.abort();
		off?.();
	};
}
