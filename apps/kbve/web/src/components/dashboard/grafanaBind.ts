import { listen, placeholder, scheduler, setRows, finder, clock } from './binder';
import {
	fetchAlerts,
	grafanaService as gs,
	type TimeRangeKey,
} from './grafanaService';
import {
	DASH,
	TILES,
	alertCounts,
	alertRow,
	alertRowHtml,
	axisMax,
	axisTicks,
	filterAlerts,
	formatBytesRate,
	grafanaView,
	linePath,
	seriesMax,
	spanOf,
	sparkValues,
	tileValue,
	timePath,
	trendText,
	windowTicks,
	type AlertFilter,
	type Reading,
} from './grafanaView';

const POLL_MS = 60_000;
const PCT = { min: 0, max: 100 };
const PLOT_W = 600;
const PLOT_H = 140;

function setText(el: Element | null, text: string): void {
	if (el && el.textContent !== text) el.textContent = text;
}

function setPath(el: Element | null, d: string): void {
	if (!el) return;
	if (d) {
		if (el.getAttribute('d') !== d) el.setAttribute('d', d);
	} else el.removeAttribute('d');
}

export function bindGrafana(root: HTMLElement): () => void {
	const $ = finder(root);
	const $$ = <T extends Element>(s: string) =>
		Array.from(root.querySelectorAll<T>(s));

	let filter: AlertFilter = 'all';
	let updatedAt = 0;

	const paintView = () => {
		const view = grafanaView(gs.$state.get());
		if (view === 'unauthenticated' || view === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['gfView'] = view;
		const btn = $<HTMLButtonElement>('[data-gf-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || gs.$refreshing.get();
			btn.toggleAttribute('data-busy', gs.$refreshing.get());
		}
		const tr = gs.$timeRange.get();
		for (const b of $$<HTMLButtonElement>('[data-gf-range]'))
			b.setAttribute('aria-pressed', String(b.dataset['gfRange'] === tr));

		const alertsErr = gs.$alertsError.get();
		const err = gs.$error.get() ?? alertsErr;
		const label = $<HTMLElement>('[data-gf-updated]');
		if (label) {
			label.style.color = err ? 'var(--kbve-status-critical)' : '';
			label.title = err ?? '';
			setText(
				label,
				err
					? err === alertsErr
						? 'Alerts failed'
						: 'Fetch failed'
					: gs.$fromCache.get()
						? 'Cached'
						: updatedAt
							? `Updated ${clock(updatedAt)}`
							: DASH,
			);
		}
	};

	const paintTiles = () => {
		const snap = gs.$snapshot.get();
		const trends = gs.$trends.get();
		const sparks = gs.$sparklines.get();
		for (const def of TILES) {
			const el = $<HTMLElement>(`[data-gf-tile="${def.id}"]`);
			if (!el) continue;
			const v = tileValue(def, snap);
			setText(el.querySelector('[data-v]'), v.value);
			setText(el.querySelector('[data-u]'), v.unit);
			el.style.setProperty('--gf-tile', v.color);
			setText(
				el.querySelector('[data-t]'),
				def.trend ? trendText(trends[def.trend]) : '',
			);
			if (def.spark)
				setPath(
					el.querySelector('[data-spark]'),
					linePath(
						sparkValues(sparks[def.spark]),
						100,
						24,
						def.kind === 'pct' ? PCT : { min: 0, max: null },
					),
				);
		}
	};

	const chart = (
		id: string,
		series: Record<string, Reading[]>,
		fmt: (v: number | null) => string,
		scale: 'pct' | 'whole' | 'any',
	) => {
		const fig = $(`[data-gf-chart="${id}"]`);
		if (!fig) return;
		// Series in one chart share a scale, so in and out stay comparable.
		const all = Object.values(series);
		const max =
			scale === 'pct'
				? 100
				: axisMax(Math.max(0, ...all.map((s) => seriesMax(s.map((p) => p.v)) ?? 0)), scale === 'whole');
		const win = gs.$window.get() ?? spanOf(all[0]!);
		let any = false;
		for (const [key, points] of Object.entries(series)) {
			const d = timePath(points, PLOT_W, PLOT_H, max, win);
			any ||= !!d;
			setPath(fig.querySelector(`[data-gf-series="${key}"]`), d);
			const last = [...points].reverse().find((p) => p.v != null)?.v ?? null;
			setText(fig.querySelector(`[data-gf-last="${key}"]`), fmt(last));
		}
		const ys = any ? axisTicks(max).map(scale === 'pct' ? (v) => `${v}%` : fmt) : [];
		const xs = any ? windowTicks(win) : [];
		fig.querySelectorAll('[data-gf-y]').forEach((el, i) => setText(el, ys[i] ?? ''));
		fig.querySelectorAll('[data-gf-x]').forEach((el, i) => setText(el, xs[i] ?? ''));
		const waiting = !any && !updatedAt && !gs.$error.get();
		fig.toggleAttribute('data-sk', waiting);
		fig.querySelector<HTMLElement>('[data-gf-empty]')!.hidden = any || waiting;
	};

	const pct = (v: number | null) => (v == null ? DASH : `${v.toFixed(1)}%`);
	const count = (v: number | null) =>
		v == null ? DASH : String(Math.round(v));
	const rate = (v: number | null) => {
		const r = formatBytesRate(v);
		return r.unit ? `${r.value} ${r.unit}` : r.value;
	};

	const paintCharts = () => {
		const ts = gs.$timeSeries.get();
		chart(
			'cpumem',
			{
				cpu: ts.map((p) => ({ t: p.timestamp, v: p.cpu })),
				memory: ts.map((p) => ({ t: p.timestamp, v: p.memory })),
			},
			pct,
			'pct',
		);
		const net = gs.$networkTimeSeries.get();
		chart(
			'network',
			{
				rx: net.map((p) => ({ t: p.timestamp, v: p.rx })),
				tx: net.map((p) => ({ t: p.timestamp, v: p.tx })),
			},
			rate,
			'any',
		);
		chart(
			'pods',
			{ pods: gs.$k8sTimeSeries.get().map((p) => ({ t: p.timestamp, v: p.pods })) },
			count,
			'whole',
		);
		chart(
			'disk',
			{ disk: gs.$diskTimeSeries.get().map((p) => ({ t: p.timestamp, v: p.disk })) },
			pct,
			'pct',
		);
	};

	const paintAlerts = () => {
		const alerts = gs.$alerts.get();
		const counts = alertCounts(alerts);
		const loaded = gs.$alertsLoaded.get();
		for (const b of $$<HTMLButtonElement>('[data-gf-filter]')) {
			const id = b.dataset['gfFilter'] as AlertFilter;
			b.setAttribute('aria-pressed', String(id === filter));
			setText(
				b.querySelector('[data-gf-count]'),
				loaded ? String(counts[id]) : DASH,
			);
		}
		const rows = filterAlerts(alerts, filter).map(alertRow);
		const list = $('[data-gf-alerts]');
		if (list) setRows(list, rows.map(alertRowHtml).join(''));
		const err = gs.$alertsError.get();
		placeholder(
			list,
			$<HTMLElement>('[data-gf-alerts-empty]'),
			!loaded && !err,
			rows.length,
			err ? err : filter === 'all' ? 'No active alerts' : `No ${filter} alerts`,
		);
	};

	const loadAlerts = async (skipCache: boolean) => {
		const uid = gs.$userId.get();
		if (!uid) return;
		try {
			const token = await gs.token();
			if (!token) {
				gs.$alertsError.set('Could not read your session');
				return;
			}
			const snap = await fetchAlerts(token, uid, skipCache);
			if (!snap) {
				gs.$alertsError.set('Could not fetch alerts from Grafana');
				return;
			}
			gs.$alertsError.set(null);
			gs.$alerts.set(snap.alerts);
			gs.$alertsFiring.set(snap.firingCount);
			gs.$alertsPending.set(snap.pendingCount);
			gs.$alertsLoaded.set(true);
		} catch (e) {
			if (e instanceof Error && e.name === 'AccessRestrictedError')
				gs.$state.set('forbidden');
			else
				gs.$alertsError.set(
					e instanceof Error ? e.message : 'Failed to load alerts',
				);
		}
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const range = t.closest<HTMLElement>('[data-gf-range]');
		if (range) return gs.setTimeRange(range.dataset['gfRange'] as TimeRangeKey);
		const f = t.closest<HTMLElement>('[data-gf-filter]');
		if (f) {
			filter = f.dataset['gfFilter'] as AlertFilter;
			return paintAlerts();
		}
		if (t.closest('[data-gf-refresh]')) {
			gs.refresh();
			void loadAlerts(true);
		}
	};
	root.addEventListener('click', onClick);

	const unsubs = [
		listen(
			[
				gs.$state,
				gs.$refreshing,
				gs.$timeRange,
				gs.$error,
				gs.$alertsError,
				gs.$fromCache,
			],
			scheduler(paintView),
		),
		listen([gs.$snapshot, gs.$trends, gs.$sparklines], scheduler(paintTiles)),
		listen(
			[
				gs.$window,
				gs.$timeSeries,
				gs.$networkTimeSeries,
				gs.$k8sTimeSeries,
				gs.$diskTimeSeries,
				gs.$error,
			],
			scheduler(paintCharts),
		),
		listen(
			[gs.$alerts, gs.$alertsLoaded, gs.$alertsError],
			scheduler(paintAlerts),
		),
		gs.$snapshot.listen(() => {
			updatedAt = Date.now();
			paintCharts();
		}),
		gs.$userId.listen(() => void loadAlerts(false)),
	];

	paintView();
	paintTiles();
	paintCharts();
	paintAlerts();
	void gs.initAuth();

	const tick = () => {
		if (
			document.visibilityState !== 'visible' ||
			gs.$state.get() !== 'authenticated'
		)
			return;
		gs.refresh();
		void loadAlerts(true);
	};
	const timer = window.setInterval(tick, POLL_MS);

	return () => {
		root.removeEventListener('click', onClick);
		unsubs.forEach((u) => u());
		window.clearInterval(timer);
	};
}
