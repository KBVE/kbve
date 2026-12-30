import type { LogLine as IndexedLogLine } from '@kbve/proto/clickhouse-schema';
import type {
	AppEvent,
	AppSummary,
	ArgoApplication,
	CardFilter,
	ClusterHealth,
	DiffLine,
	ResourceNode,
} from './argoService';
import { AUTO_SYNC_NOTE, formatAge, revisionLabel } from './argoService';
import { parseTs, toneOf } from './clickhouseView';
import { esc } from './html';

export const DASH = '—';

export type Tone = 'ok' | 'warn' | 'crit' | 'muted' | 'info';

export function healthTone(status: string | undefined): Tone {
	switch (status) {
		case 'Healthy':
			return 'ok';
		case 'Degraded':
		case 'Missing':
			return 'crit';
		case 'Progressing':
			return 'info';
		case 'Suspended':
			return 'muted';
		default:
			return 'muted';
	}
}

export function syncTone(status: string | undefined): Tone {
	if (status === 'Synced') return 'ok';
	if (status === 'OutOfSync') return 'warn';
	return 'muted';
}

export const TILES = [
	{ id: 'total', label: 'Applications' },
	{ id: 'healthy', label: 'Healthy' },
	{ id: 'synced', label: 'Synced' },
	{ id: 'degraded', label: 'Degraded' },
	{ id: 'outofsync', label: 'Out of sync' },
	{ id: 'stalled', label: 'Stalled' },
] as const;

export type TileId = (typeof TILES)[number]['id'];

export const HEALTH_TILES = [
	{ id: 'nodes', label: 'Nodes' },
	{ id: 'namespaces', label: 'Namespaces' },
	{ id: 'cpu', label: 'CPU' },
	{ id: 'memory', label: 'Memory' },
	{ id: 'disk', label: 'Disk' },
	{ id: 'podsRunning', label: 'Pods running' },
	{ id: 'podsPending', label: 'Pending' },
	{ id: 'podsFailed', label: 'Failed' },
	{ id: 'restarts', label: 'Restarts 1h' },
] as const satisfies readonly { id: keyof ClusterHealth; label: string }[];

const loadTone = (v: number): Tone => (v >= 85 ? 'crit' : v >= 65 ? 'warn' : 'ok');

export function healthTileValues(
	h: ClusterHealth | null,
): Record<keyof ClusterHealth, { value: string; tone: Tone }> {
	const out = {} as Record<keyof ClusterHealth, { value: string; tone: Tone }>;
	for (const { id } of HEALTH_TILES) {
		const v = h?.[id] ?? null;
		if (v == null) {
			out[id] = { value: DASH, tone: 'muted' };
			continue;
		}
		const pct = id === 'cpu' || id === 'memory' || id === 'disk';
		const n = Math.round(pct ? v * 10 : v) / (pct ? 10 : 1);
		out[id] = {
			value: pct ? `${n}%` : n.toLocaleString('en-US'),
			tone: pct
				? loadTone(v)
				: id === 'podsFailed' && n > 0
					? 'crit'
					: (id === 'podsPending' && n > 0) || (id === 'restarts' && n >= 5)
						? 'warn'
						: 'muted',
		};
	}
	return out;
}

/** kube-prometheus-stack's "Compute Resources / Namespace (Pods)", whose uid the mixin derives from its file name. */
export const GRAFANA_NAMESPACE_DASHBOARD =
	'https://grafana.kbve.com/d/85a562078cdf77779eaa1add43ccec1e';

export const grafanaNamespaceUrl = (ns: string) =>
	`${GRAFANA_NAMESPACE_DASHBOARD}?var-namespace=${encodeURIComponent(ns)}`;

export const clickhouseNamespaceUrl = (ns: string, range = '1h') =>
	`/dashboard/clickhouse/?range=${range}&ns=${encodeURIComponent(ns)}`;

export const APP_LOG_MINUTES = 60;
export const APP_LOG_LIMIT = 100;

export function tileValues(
	apps: readonly AppSummary[] | null,
): Record<TileId, { value: string; tone: Tone }> {
	if (!apps)
		return Object.fromEntries(
			TILES.map((t) => [t.id, { value: DASH, tone: 'muted' as Tone }]),
		) as Record<TileId, { value: string; tone: Tone }>;
	const c = appCounts(apps);
	const n = apps.length;
	return {
		total: { value: String(n), tone: 'muted' },
		healthy: {
			value: `${c.healthy}/${n}`,
			tone: c.healthy === n && n > 0 ? 'ok' : 'muted',
		},
		synced: {
			value: `${c.synced}/${n}`,
			tone: c.synced === n && n > 0 ? 'ok' : 'muted',
		},
		degraded: {
			value: String(c.degraded),
			tone: c.degraded ? 'crit' : 'muted',
		},
		outofsync: {
			value: String(c.outofsync),
			tone: c.outofsync ? 'warn' : 'muted',
		},
		stalled: { value: String(c.stalled), tone: c.stalled ? 'crit' : 'muted' },
	};
}

const isDegraded = (s: AppSummary) =>
	s.health?.status === 'Degraded' || s.health?.status === 'Missing';

export function appCounts(apps: readonly AppSummary[]) {
	return {
		all: apps.length,
		healthy: apps.filter((a) => a.health?.status === 'Healthy').length,
		synced: apps.filter((a) => a.sync?.status === 'Synced').length,
		degraded: apps.filter(isDegraded).length,
		outofsync: apps.filter((a) => a.sync?.status === 'OutOfSync').length,
		stalled: apps.filter((a) => a.stalled).length,
	};
}

export const FILTERS: readonly [CardFilter, string][] = [
	['all', 'All'],
	['degraded', 'Degraded'],
	['outofsync', 'Out of sync'],
	['stalled', 'Stalled'],
];

const syncFailed = (s: AppSummary) =>
	s.operation_phase === 'Failed' || s.operation_phase === 'Error';

// Problems first, so a red app is at the top of the list rather than found.
function rank(s: AppSummary): number {
	if (isDegraded(s)) return 0;
	if (s.stalled || syncFailed(s)) return 1;
	if (s.sync?.status === 'OutOfSync') return 2;
	if (s.health?.status === 'Progressing') return 3;
	return 4;
}

export function sortApps(apps: readonly AppSummary[]): AppSummary[] {
	return [...apps].sort(
		(a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name),
	);
}

const badge = (label: string, tone: Tone) =>
	`<span class="gf-badge" data-tone="${tone}">${esc(label)}</span>`;

function ago(iso: string | undefined, now: number): string {
	if (!iso) return '';
	const t = Date.parse(iso);
	return Number.isFinite(t) ? `${formatAge(Math.max(0, now - t))} ago` : '';
}

export function appRowHtml(s: AppSummary, now = Date.now()): string {
	const health = s.health?.status ?? 'Unknown';
	const sync = s.sync?.status ?? 'Unknown';
	const meta = [
		s.project,
		s.namespace,
		s.revision,
		// An out-of-sync app's last sync is how long it has drifted, not a clean bill.
		s.last_sync_at
			? `${syncFailed(s) ? 'sync failed' : sync === 'OutOfSync' ? 'last synced' : 'synced'} ${ago(s.last_sync_at, now)}`
			: '',
	]
		.filter(Boolean)
		.join(' · ');
	return `<li><button type="button" class="ar-app" data-ar-app="${esc(s.name)}" data-tone="${healthTone(health)}"><span class="st-dot"></span><span class="ar-app__body"><span class="ar-app__head"><span class="ar-app__name">${esc(s.name)}</span>${badge(health, healthTone(health))}${badge(sync, syncTone(sync))}${s.stalled ? badge(`stalled ${formatAge(s.stall_age_ms)}`, 'crit') : ''}${syncFailed(s) ? badge('sync failed', 'crit') : ''}</span><span class="ar-app__meta">${esc(meta)}</span>${syncFailed(s) && s.operation_message ? `<span class="ar-app__msg">${esc(s.operation_message)}</span>` : ''}${s.health?.message && health !== 'Healthy' ? `<span class="ar-app__msg">${esc(s.health.message)}</span>` : ''}</span></button></li>`;
}

// With resourceHealthSource: appTree (Argo 3's default) the app's resource list
// carries no health at all, and a "0 healthy" there would read as all broken.
function resourceCounts(r: NonNullable<AppSummary['resources']>): string {
	const reported =
		r.healthy + r.degraded + r.progressing + r.missing + r.suspended;
	return [
		`${r.total} total`,
		reported ? `${r.healthy}/${reported} healthy` : '',
		`${r.out_of_sync} out of sync`,
	]
		.filter(Boolean)
		.join(' · ');
}

const BINARY = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];

// Argo reports a pod's requests as milli-units: cpu in millicores, memory in
// thousandths of a byte.
export function infoValue(name: string, value: string): string {
	if (!/^\d+$/.test(value)) return value;
	const n = Number(value);
	if (name === 'cpu') return n >= 1000 ? `${+(n / 1000).toFixed(2)} cores` : `${n}m`;
	if (name === 'memory') {
		let b = n / 1000;
		let u = 0;
		while (b >= 1024 && u < BINARY.length - 1) {
			b /= 1024;
			u++;
		}
		return `${+b.toFixed(1)} ${BINARY[u]}`;
	}
	return value;
}

export function summaryHtml(s: AppSummary, now = Date.now()): string {
	const row = (k: string, v: string) =>
		v ? `<dt>${k}</dt><dd>${esc(v)}</dd>` : '';
	const links = s.namespace
		? `<p class="ar-links"><a class="gf-filter" href="${esc(grafanaNamespaceUrl(s.namespace))}" target="_blank" rel="noopener">Namespace metrics in Grafana</a><a class="gf-filter" href="${esc(clickhouseNamespaceUrl(s.namespace))}">Namespace logs</a></p>`
		: '';
	return `<dl class="ar-summary">${row('Project', s.project)}${row('Destination', s.namespace)}${row('Repository', s.repo_url)}${row('Path', s.path)}${row('Target', s.target_revision)}${row('Revision', s.sync?.revision ?? '')}${row('Last sync', s.last_sync_at ? `${ago(s.last_sync_at, now)} · ${s.operation_phase}` : '')}${row('Reconciled', ago(s.reconciled_at, now))}${s.resources ? row('Resources', resourceCounts(s.resources)) : ''}${s.operation_message ? row('Operation', s.operation_message) : ''}</dl>${links}`;
}

const LOG_TONE: Record<string, Tone> = { error: 'crit', warn: 'warn', info: 'muted', other: 'muted' };

/** The app's namespace as ClickHouse indexed it, newest first. */
export function logsHtml(
	rows: readonly IndexedLogLine[],
	ns: string,
	now = Date.now(),
): string {
	const more = `<p class="ar-links"><a class="gf-filter" href="${esc(clickhouseNamespaceUrl(ns))}">Open in ClickHouse logs</a></p>`;
	if (!rows.length)
		return `<p class="ar-empty">No log lines from ${esc(ns)} in the last hour</p>${more}`;
	const sorted = [...rows].sort((a, b) => (parseTs(b.timestamp) || 0) - (parseTs(a.timestamp) || 0));
	return `<p class="ar-app__meta">${rows.length >= APP_LOG_LIMIT ? `Newest ${APP_LOG_LIMIT}` : rows.length} ${rows.length === 1 ? 'line' : 'lines'} from ${esc(ns)}, last hour</p><ul class="ar-list ar-logs">${sorted
		.map((r) => {
			const level = String(r.level || 'none');
			const tone = LOG_TONE[toneOf(level)];
			const at = parseTs(r.timestamp);
			const where = [r.pod_name, r.service].filter(Boolean).join(' · ');
			return `<li class="ar-res" data-tone="${tone}"><span class="st-dot"></span><span class="ar-res__body"><span class="ar-res__head">${badge(level, tone)}<span class="ar-app__meta">${esc(where)}</span></span><span class="ar-log__msg">${esc(String(r.message ?? ''))}</span><span class="ar-app__meta">${Number.isFinite(at) ? esc(`${formatAge(Math.max(0, now - at))} ago`) : ''}</span></span></li>`;
		})
		.join('')}</ul>${more}`;
}

export function resourcesHtml(nodes: readonly ResourceNode[]): string {
	if (!nodes.length) return '<p class="ar-empty">No resources reported</p>';
	const sorted = [...nodes].sort(
		(a, b) =>
			(healthTone(a.health?.status) === 'ok' ? 1 : 0) -
				(healthTone(b.health?.status) === 'ok' ? 1 : 0) ||
			a.kind.localeCompare(b.kind) ||
			a.name.localeCompare(b.name),
	);
	return `<ul class="ar-list">${sorted
		.map((n) => {
			const h = n.health?.status;
			const info = (n.info ?? [])
				.map((i) => `${i.name}: ${infoValue(i.name, i.value)}`)
				.join(' · ');
			return `<li class="ar-res" data-tone="${healthTone(h)}"><span class="st-dot"></span><span class="ar-res__body"><span class="ar-res__head"><span class="ar-res__kind">${esc(n.kind)}</span><span class="ar-res__name">${esc(n.name)}</span>${h ? badge(h, healthTone(h)) : ''}</span>${n.namespace || info ? `<span class="ar-app__meta">${esc([n.namespace, info].filter(Boolean).join(' · '))}</span>` : ''}${n.health?.message ? `<span class="ar-app__msg">${esc(n.health.message)}</span>` : ''}</span></li>`;
		})
		.join('')}</ul>`;
}

export function eventsHtml(
	events: readonly AppEvent[],
	now = Date.now(),
): string {
	if (!events.length) return '<p class="ar-empty">No recent events</p>';
	const when = (e: AppEvent) =>
		e.lastTimestamp || e.eventTime || e.firstTimestamp || '';
	const sorted = [...events].sort((a, b) => when(b).localeCompare(when(a)));
	return `<ul class="ar-list">${sorted
		.slice(0, 100)
		.map((e) => {
			const tone: Tone = e.type === 'Warning' ? 'warn' : 'muted';
			const obj = e.involvedObject
				? `${e.involvedObject.kind ?? ''}/${e.involvedObject.name ?? ''}`
				: '';
			return `<li class="ar-res" data-tone="${tone}"><span class="st-dot"></span><span class="ar-res__body"><span class="ar-res__head"><span class="ar-res__kind">${esc(e.reason ?? 'Event')}</span><span class="ar-res__name">${esc(obj)}</span>${e.count && e.count > 1 ? badge(`×${e.count}`, 'muted') : ''}</span><span class="ar-app__msg">${esc(e.message ?? '')}</span><span class="ar-app__meta">${esc(ago(when(e), now))}</span></span></li>`;
		})
		.join('')}</ul>`;
}

export interface DiffBlock {
	title: string;
	lines: readonly DiffLine[];
}

export function diffHtml(blocks: readonly DiffBlock[]): string {
	if (!blocks.length)
		return '<p class="ar-empty">Every managed resource matches git</p>';
	return blocks
		.map(
			(b) =>
				`<section class="ar-diff"><h4>${esc(b.title)}</h4><pre>${b.lines
					.map(
						(l) =>
							`<span data-op="${l.op}">${l.op === 'add' ? '+' : l.op === 'remove' ? '-' : ' '} ${esc(l.text)}</span>`,
					)
					.join('\n')}</pre></section>`,
		)
		.join('');
}

export interface HistoryEntry {
	id: number;
	revision?: string;
	revisions?: string[];
	deployedAt?: string;
}

export function historyOf(app: ArgoApplication | undefined): HistoryEntry[] {
	const h = (app?.status as { history?: HistoryEntry[] } | undefined)?.history;
	return Array.isArray(h) ? [...h].sort((a, b) => b.id - a.id) : [];
}

export function historyHtml(
	entries: readonly HistoryEntry[],
	now = Date.now(),
	autoSync = false,
): string {
	if (!entries.length) return '<p class="ar-empty">No deployment history</p>';
	const note =
		autoSync && entries.length > 1
			? `<p class="ar-empty">${AUTO_SYNC_NOTE}</p>`
			: '';
	return `${note}<ul class="ar-list">${entries
		.map(
			(h, i) =>
				`<li class="ar-res" data-tone="${i === 0 ? 'ok' : 'muted'}"><span class="st-dot"></span><span class="ar-res__body"><span class="ar-res__head"><span class="ar-res__kind">#${h.id}</span><span class="ar-res__name">${esc(revisionLabel(h))}</span>${i === 0 ? badge('current', 'ok') : ''}</span><span class="ar-app__meta">${esc(ago(h.deployedAt, now))}</span></span>${i === 0 || autoSync ? '' : `<button type="button" class="gf-filter" data-ar-rollback="${h.id}">Roll back</button>`}</li>`,
		)
		.join('')}</ul>`;
}

// Whole manifests are hundreds of lines; only the changed hunks are read.
export function trimDiff(lines: readonly DiffLine[], ctx = 3): DiffLine[] {
	const keep = new Array<boolean>(lines.length).fill(false);
	lines.forEach((l, i) => {
		if (l.op === 'context') return;
		for (
			let k = Math.max(0, i - ctx);
			k <= Math.min(lines.length - 1, i + ctx);
			k++
		)
			keep[k] = true;
	});
	const out: DiffLine[] = [];
	let gap = false;
	lines.forEach((l, i) => {
		if (keep[i]) {
			if (gap && out.length) out.push({ op: 'context', text: '…' });
			out.push(l);
			gap = false;
		} else gap = true;
	});
	return out;
}
