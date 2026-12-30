import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { sessionToken } from './sessionFetch';
import { CubeHttpError, cubeLoad } from './cubeService';
import {
	DEFAULT_RANGE,
	PARTS,
	PER,
	RANGED,
	RANGE_PHRASE,
	RANK_SOURCE,
	granularityOf,
	legendHtml,
	logStack,
	queries,
	ranked,
	rankedHtml,
	signupStack,
	signupSummary,
	sparkSvg,
	stats,
	fmtInt,
	type CubeQuery,
	type CubeRow,
	type Granularity,
	type Part,
	type RangeKey,
	type Stack,
	type StatId,
} from './cubeView';
import { clock, finder, setText } from './binder';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';
type ChartPart = 'logs' | 'signups';

const POLL_MS = 60_000;

export interface CubeDeps {
	token: () => Promise<string | null>;
	load: (token: string, query: CubeQuery, signal: AbortSignal) => Promise<CubeRow[]>;
	chart: () => Promise<Pick<typeof import('./cubeChart'), 'mountColumns'>>;
	now: () => number;
	timezone: () => string;
}

const liveDeps: CubeDeps = {
	token: sessionToken,
	load: (token, query, signal) => cubeLoad(token, query, { signal }),
	chart: () => import('./cubeChart'),
	now: () => Date.now(),
	timezone: () => Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
};

const EMPTY_TEXT: Record<Exclude<Part, 'logs' | 'signups'>, string> = {
	services: 'No services logged',
	namespaces: 'No namespaces logged',
	players: 'No player snapshots recorded',
};

export function bindCube(
	root: HTMLElement,
	deps: CubeDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let view: View = 'loading';
	let range: RangeKey = DEFAULT_RANGE;
	let gran: Granularity = granularityOf(range);
	let uid: string | null = null;
	let disposed = false;
	let inflight: AbortController | null = null;
	let updated: number | null = null;
	const rows: Record<Part, CubeRow[] | null> = { logs: null, services: null, namespaces: null, players: null, signups: null };
	const errors: Record<Part, string | null> = { logs: null, services: null, namespaces: null, players: null, signups: null };
	const readAt: Partial<Record<Part, number>> = {};
	const drawn: Record<ChartPart, Stack | null> = { logs: null, signups: null };
	const unmount: Record<ChartPart, (() => void) | null> = { logs: null, signups: null };
	const gens: Record<ChartPart, number> = { logs: 0, signups: 0 };

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['cbView'] = v;
	};

	const stacks = () => ({
		logs: rows.logs ? logStack(rows.logs, gran) : null,
		signups: rows.signups ? signupStack(rows.signups) : null,
	});

	const partState = (p: Part, empty: boolean) =>
		rows[p] ? (empty ? 'empty' : 'full') : errors[p] ? 'error' : 'loading';

	/** What to say beside figures a later refresh could not replace. */
	const staleNote = (p: Part) =>
		rows[p] && errors[p] ? `Not refreshed since ${clock(readAt[p]!)} (${errors[p]}).` : '';

	const paintControls = () => {
		for (const b of root.querySelectorAll<HTMLElement>('[data-cb-range]'))
			b.setAttribute('aria-pressed', String(b.dataset['cbRange'] === range));
		const busy = inflight !== null;
		const refresh = $<HTMLButtonElement>('[data-cb-refresh]');
		if (refresh) {
			refresh.disabled = view !== 'ready' || busy;
			setText(refresh, busy ? 'Loading…' : 'Refresh');
		}
		setText(
			$('[data-cb-updated]'),
			updated
				? `Updated ${new Date(updated).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`
				: busy
					? '…'
					: '',
		);
		setText($('[data-cb-logs-sub]'), `By level, ${PER[gran]}, ${RANGE_PHRASE[range]}.`);
	};

	const paintStats = (s: ReturnType<typeof stacks>) => {
		const out = stats({
			logs: s.logs,
			logsError: !!errors.logs,
			signups: s.signups,
			signupsError: !!errors.signups,
			range,
			now: deps.now(),
		});
		for (const id of Object.keys(out) as StatId[]) {
			setText($(`[data-cb-stat="${id}"]`), out[id].value);
			const stale = staleNote(id === 'errors' || id === 'rate' ? 'logs' : 'signups');
			setText($(`[data-cb-stat-note="${id}"]`), [out[id].note, stale].filter(Boolean).join('. '));
			const cell = $<HTMLElement>(`[data-cb-stat-cell="${id}"]`);
			if (cell) {
				if (out[id].tone) cell.dataset['tone'] = out[id].tone;
				else delete cell.dataset['tone'];
			}
		}
	};

	const paintTrend = (signups: Stack | null) => {
		const spark = $<HTMLElement>('[data-cb-spark]');
		if (!signups) {
			setText($('[data-cb-trend-value]'), errors.signups ? '—' : '…');
			setText($('[data-cb-trend-note]'), errors.signups ? `Signups unavailable (${errors.signups}).` : '');
			if (spark) spark.innerHTML = '';
			return;
		}
		const sum = signupSummary(signups, deps.now());
		setText($('[data-cb-trend-value]'), fmtInt(sum.thisMonth));
		setText(
			$('[data-cb-trend-note]'),
			[
				signups.buckets.length
					? sum.delta === 0
						? `Level with all of ${sum.lastLabel} so far.`
						: `${fmtInt(Math.abs(sum.delta))} ${sum.delta > 0 ? 'ahead of' : 'behind'} all of ${sum.lastLabel}, with the month still running.`
					: 'No signups recorded yet.',
				staleNote('signups'),
			]
				.filter(Boolean)
				.join(' '),
		);
		if (spark) {
			const html = sparkSvg(signups.buckets.slice(-12).map((b) => b.total));
			if (spark.innerHTML !== html) spark.innerHTML = html;
		}
	};

	const msgFor = (p: Part, state: string, label: string, emptyText: string) =>
		state === 'error'
			? `${label} unavailable (${errors[p]}).`
			: state === 'loading'
				? `Loading ${label.toLowerCase()}…`
				: [state === 'empty' ? emptyText : '', staleNote(p)].filter(Boolean).join(' ');

	const paintChart = async (p: ChartPart, stack: Stack | null, label: string, emptyText: string, aria: string) => {
		const cell = $<HTMLElement>(`[data-cb-part="${p}"]`);
		const host = $<HTMLElement>(`[data-cb-chart="${p}"]`);
		if (!cell || !host) return;
		const state = partState(p, !stack?.buckets.length);
		cell.dataset['state'] = state;
		cell.toggleAttribute('data-stale', !!staleNote(p));
		setText(cell.querySelector('[data-cb-msg]'), msgFor(p, state, label, emptyText));
		if (state !== 'full' || !stack) {
			unmount[p]?.();
			unmount[p] = null;
			drawn[p] = null;
			return;
		}
		if (drawn[p] && JSON.stringify(drawn[p]) === JSON.stringify(stack)) return;
		drawn[p] = stack;
		const gen = ++gens[p];
		const { mountColumns } = await deps.chart();
		if (disposed || gen !== gens[p] || drawn[p] !== stack) return;
		unmount[p]?.();
		unmount[p] = mountColumns(host, stack, p === 'logs' ? gran : 'month', aria);
	};

	const paintRanks = () => {
		for (const p of ['services', 'namespaces', 'players'] as const) {
			const cell = $<HTMLElement>(`[data-cb-part="${p}"]`);
			const list = $<HTMLElement>(`[data-cb-rank="${p}"]`);
			if (!cell || !list) continue;
			const [dim, measure] = RANK_SOURCE[p];
			const items = rows[p] ? ranked(rows[p]!, dim, measure) : [];
			const state = partState(p, !items.length);
			cell.dataset['state'] = state;
			cell.toggleAttribute('data-stale', !!staleNote(p));
			const html = state === 'full' ? rankedHtml(items) : '';
			if (list.innerHTML !== html) list.innerHTML = html;
			const empty = RANGED[p] ? `${EMPTY_TEXT[p]} ${RANGE_PHRASE[range]}.` : `${EMPTY_TEXT[p]}.`;
			setText(cell.querySelector('[data-cb-msg]'), msgFor(p, state, 'Ranking', empty));
		}
	};

	const paint = () => {
		const s = stacks();
		paintControls();
		paintStats(s);
		paintTrend(s.signups);
		const legend = $<HTMLElement>('[data-cb-legend]');
		if (legend) {
			const html = s.logs ? legendHtml(s.logs) : '';
			if (legend.innerHTML !== html) legend.innerHTML = html;
		}
		paintRanks();
		const per = PER[gran];
		void paintChart(
			'logs',
			s.logs,
			'Log volume',
			`No log lines ${RANGE_PHRASE[range]}.`,
			s.logs ? `Log lines by level ${per}, ${s.logs.total.toLocaleString('en-US')} ${RANGE_PHRASE[range]}` : '',
		);
		void paintChart(
			'signups',
			s.signups,
			'Signups',
			'No signups recorded yet.',
			s.signups ? `New accounts per month, ${s.signups.total.toLocaleString('en-US')} in all` : '',
		);
	};

	const load = async () => {
		if (!uid || disposed) return;
		const id = uid;
		inflight?.abort();
		const ctl = new AbortController();
		inflight = ctl;
		paintControls();
		try {
			const token = await deps.token();
			if (ctl.signal.aborted || disposed || uid !== id) return;
			if (!token) {
				for (const p of PARTS) errors[p] = 'could not read your session';
				return;
			}
			const q = queries(range, deps.timezone());
			const settled = await Promise.allSettled(PARTS.map((p) => deps.load(token, q[p], ctl.signal)));
			if (ctl.signal.aborted || disposed || uid !== id) return;
			let ok = false;
			settled.forEach((r, i) => {
				const p = PARTS[i]!;
				if (r.status === 'fulfilled') {
					rows[p] = r.value;
					readAt[p] = deps.now();
					errors[p] = null;
					ok = true;
					return;
				}
				const e = r.reason;
				if (e instanceof CubeHttpError && (e.status === 401 || e.status === 403)) {
					setView(e.status === 401 ? 'unauthenticated' : 'forbidden');
					return;
				}
				errors[p] = e instanceof Error ? e.message : 'query failed';
			});
			if (ok) updated = deps.now();
		} finally {
			if (inflight === ctl) inflight = null;
			if (!disposed) paint();
		}
	};

	const setRange = (next: RangeKey) => {
		if (next === range) return;
		range = next;
		gran = granularityOf(next);
		for (const p of PARTS)
			if (RANGED[p]) {
				rows[p] = null;
				errors[p] = null;
			}
		paint();
		void load();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const r = t.closest<HTMLElement>('[data-cb-range]');
		if (r) return setRange(r.dataset['cbRange'] as RangeKey);
		if (t.closest('[data-cb-refresh]')) void load();
	};
	root.addEventListener('click', onClick);

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			inflight?.abort();
			setView('unauthenticated');
			paintControls();
			return;
		}
		if (uid === id) return;
		uid = id;
		updated = null;
		for (const p of PARTS) rows[p] = errors[p] = null;
		if (view !== 'forbidden') setView('ready');
		paint();
		void load();
	};

	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && uid && view === 'ready' && !inflight) void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		window.clearInterval(timer);
		inflight?.abort();
		unmount.logs?.();
		unmount.signups?.();
		off?.();
	};
}
