import type {
	Alert,
	DashboardState,
	MetricSnapshot,
	QueryWindow,
	SparklinePoint,
	TrendInfo,
} from './grafanaService';
import { RESOURCE_THRESHOLDS } from './grafanaService';
import { esc } from './html';

export type TileKind = 'pct' | 'count' | 'bytes' | 'warn' | 'crit';

export interface TileDef {
	id: keyof MetricSnapshot;
	label: string;
	kind: TileKind;
	spark?: string;
	trend?: string;
}

// Order is the reading order of the grid: load first, then what is running,
// then what is wrong.
export const TILES: readonly TileDef[] = [
	{ id: 'cpu', label: 'CPU', kind: 'pct', spark: 'cpu', trend: 'cpu' },
	{
		id: 'memory',
		label: 'Memory',
		kind: 'pct',
		spark: 'memory',
		trend: 'memory',
	},
	{ id: 'disk', label: 'Disk', kind: 'pct', spark: 'disk', trend: 'disk' },
	{ id: 'pvcUsage', label: 'Volumes', kind: 'pct' },
	{ id: 'networkRx', label: 'Network in', kind: 'bytes' },
	{ id: 'networkTx', label: 'Network out', kind: 'bytes' },
	{
		id: 'pods',
		label: 'Pods running',
		kind: 'count',
		spark: 'pods',
		trend: 'pods',
	},
	{ id: 'nodes', label: 'Nodes', kind: 'count' },
	{ id: 'containers', label: 'Containers', kind: 'count', trend: 'containers' },
	{
		id: 'deployments',
		label: 'Deployments',
		kind: 'count',
		trend: 'deployments',
	},
	{ id: 'pendingPods', label: 'Pending pods', kind: 'warn' },
	{ id: 'failedPods', label: 'Failed pods', kind: 'crit' },
	{ id: 'podRestarts', label: 'Restarts', kind: 'warn' },
];

export const DASH = '—';

export function formatBytesRate(v: number | null): {
	value: string;
	unit: string;
} {
	if (v == null || Number.isNaN(v)) return { value: DASH, unit: '' };
	const steps: [number, string][] = [
		[1e9, 'GB/s'],
		[1e6, 'MB/s'],
		[1e3, 'KB/s'],
	];
	for (const [n, unit] of steps)
		if (v >= n) return { value: (v / n).toFixed(1), unit };
	return { value: v.toFixed(0), unit: 'B/s' };
}

export interface TileValue {
	value: string;
	unit: string;
	color: string;
}

const MUTED = 'var(--sl-color-gray-3)';
const PLAIN = 'var(--sl-color-white)';
const WARN = 'var(--kbve-status-warning)';
const CRIT = 'var(--kbve-status-critical)';
const OK = 'var(--kbve-status-healthy)';

export function loadColor(v: number): string {
	if (v >= RESOURCE_THRESHOLDS.crit) return CRIT;
	if (v >= RESOURCE_THRESHOLDS.warn) return WARN;
	return OK;
}

export function tileValue(def: TileDef, snap: MetricSnapshot): TileValue {
	const raw = snap[def.id];
	if (raw == null || Number.isNaN(raw))
		return { value: DASH, unit: '', color: MUTED };
	switch (def.kind) {
		case 'pct':
			return { value: raw.toFixed(1), unit: '%', color: loadColor(raw) };
		case 'bytes':
			return { ...formatBytesRate(raw), color: PLAIN };
		case 'warn':
			return {
				value: String(Math.round(raw)),
				unit: '',
				color: raw > 0 ? WARN : MUTED,
			};
		case 'crit':
			return {
				value: String(Math.round(raw)),
				unit: '',
				color: raw > 0 ? CRIT : MUTED,
			};
		default:
			return { value: String(Math.round(raw)), unit: '', color: PLAIN };
	}
}

export function trendText(t: TrendInfo | undefined): string {
	if (!t || t.percentChange == null) return '';
	const arrow = t.direction === 'up' ? '↑' : t.direction === 'down' ? '↓' : '→';
	return `${arrow} ${Math.abs(t.percentChange).toFixed(1)}%`;
}

// One path through the series, scaled into a w×h box. A fixed domain (0..100
// for percentages) keeps a flat 3% line looking flat rather than stretched to
// fill the box; null max means fit to the data.
export function linePath(
	values: readonly (number | null)[],
	w: number,
	h: number,
	domain: { min: number; max: number | null } = { min: 0, max: null },
): string {
	const pts = values
		.map((v, i) => [i, v] as const)
		.filter(
			(p): p is readonly [number, number] =>
				p[1] != null && !Number.isNaN(p[1]),
		);
	if (pts.length < 2) return '';
	const last = values.length - 1;
	const max = domain.max ?? Math.max(...pts.map((p) => p[1]));
	const span = max - domain.min || 1;
	const pad = 1;
	return pts
		.map(([i, v], n) => {
			const x = (i / last) * w;
			const y =
				h - pad - ((Math.min(v, max) - domain.min) / span) * (h - 2 * pad);
			return `${n ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`;
		})
		.join('');
}

export interface Reading {
	t: number;
	v: number | null;
}

/** One path placed by time over `win`, broken wherever a sample is missing. */
export function timePath(
	points: readonly Reading[],
	w: number,
	h: number,
	max: number,
	win: QueryWindow,
): string {
	const pad = 1;
	const runs: string[][] = [];
	let prev: number | null = null;
	for (const { t, v } of points) {
		if (v == null || Number.isNaN(v)) continue;
		const x = ((t - win.start) / (win.end - win.start || 1)) * w;
		const y = h - pad - (Math.min(v, max) / (max || 1)) * (h - 2 * pad);
		// Half a step of slack: samples sit on the query's own grid.
		if (prev === null || t - prev > win.step * 1.5) runs.push([]);
		runs[runs.length - 1]!.push(`${x.toFixed(1)} ${y.toFixed(1)}`);
		prev = t;
	}
	return runs.map((r) => `M${r.join('L')}${r.length > 1 ? '' : 'h0'}`).join('');
}

/** The window the readings themselves span, for a cache written without one. */
export function spanOf(points: readonly Reading[]): QueryWindow {
	const ts = points.map((p) => p.t);
	const gaps = ts.slice(1).map((t, i) => t - ts[i]!);
	return { start: ts[0] ?? 0, end: ts[ts.length - 1] ?? 0, step: gaps.length ? Math.min(...gaps) : 0 };
}

/** The top of a scale from zero whose four steps are round numbers. */
export function axisMax(max: number, whole = false): number {
	const raw = Math.max(1, max / 4);
	const mag = 10 ** Math.floor(Math.log10(raw));
	const step = [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]
		.map((m) => m * mag)
		.find((s) => s >= raw && (!whole || Number.isInteger(s)));
	return 4 * (step ?? 10 * mag);
}

export const axisTicks = (max: number): number[] => [4, 3, 2, 1, 0].map((n) => (max * n) / 4);

export function windowTicks(win: QueryWindow): string[] {
	const long = win.end - win.start > 86_400;
	return [win.start, (win.start + win.end) / 2, win.end].map((t) => {
		const d = new Date(t * 1000);
		return long
			? d.toLocaleDateString([], { month: 'short', day: 'numeric' })
			: d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
	});
}

export function sparkValues(
	points: readonly SparklinePoint[] | undefined,
): number[] {
	return (points ?? []).map((p) => p.v);
}

export function seriesMax(values: readonly (number | null)[]): number | null {
	let max: number | null = null;
	for (const v of values)
		if (v != null && !Number.isNaN(v) && (max == null || v > max)) max = v;
	return max;
}

export interface AlertRowView {
	key: string;
	name: string;
	state: string;
	severity: string;
	summary: string;
	where: string;
	since: string;
	color: string;
}

export function severityColor(sev: string): string {
	const s = sev.toLowerCase();
	if (s === 'critical' || s === 'high') return CRIT;
	if (s === 'warning' || s === 'medium') return WARN;
	return MUTED;
}

export function alertRow(a: Alert): AlertRowView {
	const l = a.labels ?? {};
	const an = a.annotations ?? {};
	const name = l['alertname'] ?? '(unnamed alert)';
	const instance = l['instance'] ?? '';
	const namespace = l['namespace'] ?? l['kubernetes_namespace'] ?? '';
	const pod = l['pod'] ?? l['kubernetes_pod_name'] ?? '';
	const severity = (l['severity'] ?? 'unknown').toLowerCase();
	return {
		key: instance ? `${name}:${instance}` : name,
		name,
		state: a.state,
		severity,
		summary: an['summary'] ?? an['description'] ?? '',
		where: [namespace, pod].filter(Boolean).join(' / '),
		since: a.activeAt ? new Date(a.activeAt).toLocaleString() : '',
		color: severityColor(severity),
	};
}

export type AlertFilter = 'all' | 'firing' | 'pending' | 'critical';

export function filterAlerts(
	alerts: readonly Alert[],
	f: AlertFilter,
): Alert[] {
	if (f === 'all') return [...alerts];
	if (f === 'critical')
		return alerts.filter((a) => {
			const s = (a.labels?.['severity'] ?? '').toLowerCase();
			return s === 'critical' || s === 'high';
		});
	return alerts.filter((a) => a.state === f);
}

export function alertCounts(
	alerts: readonly Alert[],
): Record<AlertFilter, number> {
	return {
		all: alerts.length,
		firing: filterAlerts(alerts, 'firing').length,
		pending: filterAlerts(alerts, 'pending').length,
		critical: filterAlerts(alerts, 'critical').length,
	};
}

export function alertRowHtml(r: AlertRowView): string {
	return `<li class="gf-alert" data-state="${esc(r.state)}"><span class="gf-alert__dot" style="background:${r.color}"></span><div class="gf-alert__body"><div class="gf-alert__head"><span class="gf-alert__name">${esc(r.name)}</span><span class="gf-badge" data-tone="${r.state === 'firing' ? 'crit' : r.state === 'pending' ? 'warn' : 'muted'}">${esc(r.state)}</span><span class="gf-badge" data-tone="${r.color === CRIT ? 'crit' : r.color === WARN ? 'warn' : 'muted'}">${esc(r.severity)}</span></div>${r.summary ? `<p class="gf-alert__summary">${esc(r.summary)}</p>` : ''}${r.where || r.since ? `<p class="gf-alert__meta">${esc([r.where, r.since && `since ${r.since}`].filter(Boolean).join(' · '))}</p>` : ''}</div></li>`;
}

// Which frame the page shows. A stored staff session paints 'ready' with dashes
// before auth answers; the binder confirms or withdraws it.
export type GrafanaView = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

export function grafanaView(state: DashboardState): GrafanaView {
	if (state === 'authenticated') return 'ready';
	return state;
}
