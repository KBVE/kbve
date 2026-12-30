import type {
	ErrorGroup,
	FiringAlert,
	LogLine,
	LogStat,
	LogVolumeBucket,
} from '@kbve/proto/clickhouse-schema';
import { esc } from './html';

export const DASH = '—';

export const RANGES = [
	{ id: '1h', label: '1h', minutes: 60 },
	{ id: '6h', label: '6h', minutes: 360 },
	{ id: '24h', label: '24h', minutes: 1440 },
	{ id: '3d', label: '3d', minutes: 4320 },
	{ id: '7d', label: '7d', minutes: 10080 },
] as const;

export type RangeId = (typeof RANGES)[number]['id'];
export const DEFAULT_RANGE: RangeId = '6h';

export const LEVELS = [
	{ id: '', label: 'All' },
	{ id: 'error', label: 'Errors' },
	{ id: 'warn', label: 'Warnings' },
	{ id: 'info', label: 'Info' },
] as const;

export type LevelId = (typeof LEVELS)[number]['id'];

export type Tone = 'error' | 'warn' | 'info' | 'other';

/** Emitters disagree on spelling; everything collapses to four tones. */
export function toneOf(level: string): Tone {
	const l = level.toLowerCase();
	if (l === 'error' || l === 'fatal' || l === 'critical' || l === 'panic')
		return 'error';
	if (l === 'warn' || l === 'warning') return 'warn';
	if (l === 'info' || l === 'notice') return 'info';
	return 'other';
}

export interface Mix {
	total: number;
	error: number;
	warn: number;
	info: number;
	other: number;
}

const emptyMix = (): Mix => ({ total: 0, error: 0, warn: 0, info: 0, other: 0 });

export interface ServiceStat extends Mix {
	name: string;
}

export interface NamespaceStat extends Mix {
	name: string;
	services: ServiceStat[];
}

export interface StatsView {
	all: Mix;
	namespaces: NamespaceStat[];
	services: number;
}

function add(m: Mix, tone: Tone, n: number): void {
	m.total += n;
	m[tone] += n;
}

export function shapeStats(rows: readonly LogStat[]): StatsView {
	const all = emptyMix();
	const byNs = new Map<string, NamespaceStat>();
	const svcKeys = new Set<string>();
	for (const r of rows) {
		const n = r.cnt;
		if (n <= 0) continue;
		const tone = toneOf(r.level);
		const nsName = r.pod_namespace || '(none)';
		const svcName = r.service || '(none)';
		add(all, tone, n);
		let ns = byNs.get(nsName);
		if (!ns) {
			ns = { name: nsName, services: [], ...emptyMix() };
			byNs.set(nsName, ns);
		}
		add(ns, tone, n);
		let svc = ns.services.find((s) => s.name === svcName);
		if (!svc) {
			svc = { name: svcName, ...emptyMix() };
			ns.services.push(svc);
		}
		add(svc, tone, n);
		svcKeys.add(`${nsName}/${svcName}`);
	}
	// Trouble first, volume second: a quiet namespace with errors outranks a
	// loud one that is only chatty.
	const rank = (a: Mix, b: Mix) =>
		b.error - a.error || b.warn - a.warn || b.total - a.total;
	const namespaces = [...byNs.values()].sort(rank);
	for (const ns of namespaces) ns.services.sort(rank);
	return { all, namespaces, services: svcKeys.size };
}

export const fmt = (n: number) => n.toLocaleString('en-US');

/** Short form for tight columns: 1.2k, 34k, 1.1M. */
export function compact(n: number): string {
	if (n < 1000) return String(n);
	if (n < 10_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, '')}k`;
	if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
	return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
}

const pct = (part: number, whole: number) =>
	whole > 0 ? ((part / whole) * 100).toFixed(3) : '0';

/** A level-mix bar. `scale` is the bar's share of its track, so rows can be
 *  drawn against the loudest one. */
export function mixBarHtml(m: Mix, scale = 1): string {
	const seg = (tone: Tone) =>
		m[tone] > 0
			? `<span class="chx-bar__seg" data-tone="${tone}" style="flex-grow:${m[tone]}"></span>`
			: '';
	return `<span class="chx-bar" style="--chx-scale:${Math.max(scale, 0.004).toFixed(4)}">${seg('error')}${seg('warn')}${seg('info')}${seg('other')}</span>`;
}

export function mixShares(m: Mix): Record<Tone, string> {
	return {
		error: pct(m.error, m.total),
		warn: pct(m.warn, m.total),
		info: pct(m.info, m.total),
		other: pct(m.other, m.total),
	};
}

function countCell(n: number, tone: Tone): string {
	return n > 0
		? `<span class="chx-n" data-tone="${tone}">${fmt(n)}</span>`
		: `<span class="chx-n chx-n--zero">0</span>`;
}

export function namespaceRowsHtml(
	namespaces: readonly NamespaceStat[],
	selected: string,
): string {
	const loudest = namespaces.reduce((m, n) => Math.max(m, n.total), 0);
	return namespaces
		.map((ns) => {
			const services = ns.services
				.map(
					(s) =>
						`<li><button type="button" class="chx-svc" data-ch-filter="svc" data-ns="${esc(ns.name)}" data-value="${esc(s.name)}" title="Show ${esc(s.name)} in the feed"><span class="chx-svc__name">${esc(s.name)}</span>${mixBarHtml(s, ns.total ? s.total / ns.total : 0)}<span class="chx-svc__n">${fmt(s.total)}</span></button></li>`,
				)
				.join('');
			const on = ns.name === selected;
			return `<li class="chx-ns" data-ns="${esc(ns.name)}"${on ? ' data-selected' : ''}><button type="button" class="chx-ns__pick" data-pick-ns="${esc(ns.name)}" aria-pressed="${on}"><span class="chx-ns__name">${esc(ns.name)}</span>${mixBarHtml(ns, loudest ? ns.total / loudest : 0)}${countCell(ns.error, 'error')}${countCell(ns.warn, 'warn')}<span class="chx-n chx-n--total">${fmt(ns.total)}</span></button><details class="chx-ns__more"><summary aria-label="Services in ${esc(ns.name)}">${ns.services.length} ${ns.services.length === 1 ? 'service' : 'services'}</summary><ul class="chx-svcs">${services}</ul></details></li>`;
		})
		.join('');
}

/** ClickHouse sends `2026-11-20 16:37:39.123` in UTC with no zone. */
export function parseTs(raw: string | undefined | null): number {
	if (!raw) return Number.NaN;
	const iso = raw.includes('T') ? raw : raw.replace(' ', 'T');
	return Date.parse(/[zZ]|[+-]\d\d:?\d\d$/.test(iso) ? iso : `${iso}Z`);
}

export function ago(at: number, now: number): string {
	if (!Number.isFinite(at)) return DASH;
	const s = Math.max(0, Math.round((now - at) / 1000));
	if (s < 60) return `${s}s ago`;
	const m = Math.round(s / 60);
	if (m < 60) return `${m}m ago`;
	const h = Math.round(m / 60);
	if (h < 48) return `${h}h ago`;
	return `${Math.round(h / 24)}d ago`;
}

export function clock(at: number): string {
	if (!Number.isFinite(at)) return DASH;
	const d = new Date(at);
	return d.toLocaleTimeString([], {
		hour: '2-digit',
		minute: '2-digit',
		second: '2-digit',
		hour12: false,
	});
}

/** The longest stretch of a signature the proxy did not mask, so a search
 *  for it finds the group's raw lines. The search reads messages only, so the
 *  error appended to a signature is left out. */
export function searchFrom(signature: string): string {
	const parts = signature
		.split(' | error: ')[0]
		.split(/<id>|\bN\b|N(?=[^a-z])|(?<=[^A-Za-z])N/)
		.map((p) => p.replace(/^[^A-Za-z]+|[^A-Za-z)\]]+$/g, '').trim());
	const best = parts.reduce((a, b) => (b.length > a.length ? b : a), '');
	return best.length > 60 ? best.slice(0, 60).replace(/\s+\S*$/, '') : best;
}

export type Direction = 'rising' | 'falling' | 'steady' | 'gone';

/** The last quarter of the window against the first: enough to tell a
 *  growing error from a fading one without pretending to forecast. */
export function direction(trend: readonly number[]): Direction {
	if (trend.length < 4) return 'steady';
	const q = Math.max(1, Math.floor(trend.length / 4));
	const head = trend.slice(0, q).reduce((a, b) => a + b, 0);
	const tail = trend.slice(-q).reduce((a, b) => a + b, 0);
	if (tail === 0 && head > 0) return 'gone';
	if (tail > head * 1.5 + 1) return 'rising';
	if (head > tail * 1.5 + 1) return 'falling';
	return 'steady';
}

const DIRECTION_LABEL: Record<Direction, string> = {
	rising: 'Rising',
	falling: 'Fading',
	steady: 'Steady',
	gone: 'Stopped',
};

function sparkHtml(trend: readonly number[]): string {
	const top = Math.max(...trend, 1);
	const w = 4;
	const gap = 1.5;
	const bars = trend
		.map((n, i) => {
			const h = n ? Math.max((n / top) * 14, 1.5) : 0.75;
			return `<rect x="${(i * (w + gap)).toFixed(1)}" y="${(16 - h).toFixed(1)}" width="${w}" height="${h.toFixed(1)}"${n ? '' : ' class="chx-spark__zero"'}/>`;
		})
		.join('');
	return `<svg class="chx-spark" viewBox="0 0 ${(trend.length * (w + gap) - gap).toFixed(1)} 16" aria-hidden="true" focusable="false">${bars}</svg>`;
}

/** Started inside the window rather than already running when it opened. */
export function isNew(firstSeen: number, now: number, windowMinutes: number): boolean {
	if (!Number.isFinite(firstSeen)) return false;
	return now - firstSeen < windowMinutes * 60_000 * 0.9;
}

export function errorGroupsHtml(
	groups: readonly ErrorGroup[],
	now: number,
	windowMinutes = 360,
): string {
	const top = groups.reduce((m, g) => Math.max(m, g.cnt), 0);
	return groups
		.map((g) => {
			const n = g.cnt;
			const seen = parseTs(g.last_seen);
			const first = parseTs(g.first_seen);
			const trend = g.trend;
			const dir = trend.length ? direction(trend) : null;
			const fresh = isNew(first, now, windowMinutes);
			const badges = `${fresh ? `<span class="chx-badge chx-badge--new" title="First seen ${esc(ago(first, now))}">New, started ${esc(ago(first, now))}</span>` : ''}${dir ? `<span class="chx-trend" data-dir="${dir}">${sparkHtml(trend)}<span>${DIRECTION_LABEL[dir]}</span></span>` : ''}`;
			return `<li class="chx-eg"${fresh ? ' data-new' : ''}><details><summary class="chx-eg__head"><span class="chx-eg__count">×${fmt(n)}</span>${badges ? `<span class="chx-eg__badges">${badges}</span>` : ''}<span class="chx-eg__meter" style="--chx-scale:${top ? (n / top).toFixed(4) : 0}"></span><span class="chx-eg__where">${esc(g.pod_namespace)} / ${esc(g.service)}</span><time class="chx-eg__seen" datetime="${Number.isFinite(seen) ? new Date(seen).toISOString() : ''}">${ago(seen, now)}</time><span class="chx-eg__sig">${esc(g.signature)}</span></summary><pre class="chx-eg__sample">${esc(g.sample)}</pre><div class="chx-actions"><button type="button" class="chx-act" data-ch-trace data-ns="${esc(g.pod_namespace)}" data-q="${esc(searchFrom(g.signature))}">Show these lines in the feed</button><button type="button" class="chx-act" data-ch-copy>Copy sample</button></div></details></li>`;
		})
		.join('');
}

function metadataText(meta: unknown): string {
	if (meta == null || meta === '') return '';
	if (typeof meta === 'string') {
		try {
			return JSON.stringify(JSON.parse(meta), null, 2);
		} catch {
			return meta;
		}
	}
	return JSON.stringify(meta, null, 2);
}

/** Stable enough to tell a line already on screen from one that just came in. */
export function logKey(r: LogLine): string {
	const msg = String(r.message ?? '');
	let h = 0;
	for (let i = 0; i < msg.length; i++) h = (h * 31 + msg.charCodeAt(i)) | 0;
	return `${r.timestamp ?? ''}|${r.pod_name ?? ''}|${h}`;
}

export function logRowsHtml(rows: readonly LogLine[]): string {
	return rows
		.map((r) => {
			const at = parseTs(r.timestamp as string);
			const tone = toneOf(String(r.level ?? ''));
			const meta = metadataText((r as { metadata?: unknown }).metadata);
			const ns = String(r.pod_namespace ?? '');
			const svc = String(r.service ?? '');
			const pod = String(r.pod_name ?? '');
			const act = (kind: string, value: string, label: string) =>
				value
					? `<button type="button" class="chx-act" data-ch-filter="${kind}" data-ns="${esc(ns)}" data-value="${esc(value)}">${label} <code>${esc(value)}</code></button>`
					: '';
			return `<li class="chx-log" data-tone="${tone}" data-key="${esc(logKey(r))}"><details><summary class="chx-log__row"><time class="chx-log__time" datetime="${Number.isFinite(at) ? new Date(at).toISOString() : ''}" title="${esc(String(r.timestamp ?? ''))} UTC">${clock(at)}</time><span class="chx-level" data-tone="${tone}">${esc(String(r.level || 'none'))}</span><span class="chx-log__where">${esc(String(r.pod_namespace ?? ''))}<span class="chx-log__svc">${esc(String(r.service ?? ''))}</span></span><span class="chx-log__msg">${esc(String(r.message ?? ''))}</span></summary><div class="chx-log__detail"><dl><dt>Pod</dt><dd>${esc(String(r.pod_name ?? DASH))}</dd><dt>Time</dt><dd>${esc(String(r.timestamp ?? DASH))} UTC</dd></dl><pre>${esc(String(r.message ?? ''))}</pre>${meta ? `<pre class="chx-log__meta">${esc(meta)}</pre>` : ''}<div class="chx-actions">${act('ns', ns, 'Only')}${act('svc', svc, 'Only')}${act('pod', pod, 'Only')}<button type="button" class="chx-act" data-ch-copy>Copy line</button></div></div></details></li>`;
		})
		.join('');
}

export interface Filters {
	range: RangeId;
	ns: string;
	svc: string;
	pod: string;
	level: LevelId;
	q: string;
	/** Unix seconds; both set narrows the feed to one volume bucket. */
	from: number;
	to: number;
	/** Heartbeats are left out unless asked for. */
	hb: boolean;
}

const RANGE_IDS = new Set<string>(RANGES.map((r) => r.id));
const LEVEL_IDS = new Set<string>(LEVELS.map((l) => l.id));

export function readFilters(search: string): Filters {
	const p = new URLSearchParams(search);
	const range = p.get('range') ?? '';
	const level = p.get('level') ?? '';
	return {
		range: (RANGE_IDS.has(range) ? range : DEFAULT_RANGE) as RangeId,
		ns: p.get('ns') ?? '',
		svc: p.get('svc') ?? '',
		pod: p.get('pod') ?? '',
		level: (LEVEL_IDS.has(level) ? level : '') as LevelId,
		q: (p.get('q') ?? '').slice(0, 100),
		...windowFrom(p.get('from'), p.get('to')),
		hb: p.get('hb') === '1',
	};
}

export function writeFilters(f: Filters): string {
	const p = new URLSearchParams();
	if (f.range !== DEFAULT_RANGE) p.set('range', f.range);
	if (f.ns) p.set('ns', f.ns);
	if (f.svc) p.set('svc', f.svc);
	if (f.pod) p.set('pod', f.pod);
	if (f.level) p.set('level', f.level);
	if (f.q) p.set('q', f.q);
	if (f.from && f.to) {
		p.set('from', String(f.from));
		p.set('to', String(f.to));
	}
	if (f.hb) p.set('hb', '1');
	const s = p.toString();
	return s ? `?${s}` : '';
}

function windowFrom(from: string | null, to: string | null): { from: number; to: number } {
	const a = Number(from);
	const b = Number(to);
	return Number.isInteger(a) && Number.isInteger(b) && a > 0 && b > a ? { from: a, to: b } : { from: 0, to: 0 };
}

/** observability.logs keeps 8 days (schemas/clickhouse/migrations/
 *  20260520_logs_raw_to_replicated.sql); a window whose predecessor reaches
 *  past that compares against deleted data. */
export const RETENTION_MINUTES = 8 * 1440;

export const comparable = (minutes: number) => minutes * 2 <= RETENTION_MINUTES;

/** How a figure moved against the window before it, in words a glance can take. */
export function delta(
	now: number,
	before: number | null | undefined,
	period: string,
): { text: string; dir: 'up' | 'down' | 'flat' | 'new' } | null {
	if (before == null) return null;
	if (before === 0)
		return now > 0
			? { text: `none the previous ${period}`, dir: 'new' }
			: { text: `none the previous ${period} either`, dir: 'flat' };
	const pct = Math.round(((now - before) / before) * 100);
	if (pct === 0) return { text: `same as the previous ${period}`, dir: 'flat' };
	return { text: `${pct > 0 ? '+' : '−'}${Math.abs(pct)}% vs previous ${period}`, dir: pct > 0 ? 'up' : 'down' };
}

export const minutesOf = (id: RangeId) =>
	RANGES.find((r) => r.id === id)?.minutes ?? 360;

// Volume: the whole window, bucketed by the proxy, so the page shows more
// than the newest page of rows.
const NICE_BUCKETS = [60, 120, 300, 600, 900, 1800, 3600];

/** About seventy bars whatever the range, snapped to a readable interval and
 *  capped at the proxy's hour. */
export function bucketFor(minutes: number): number {
	const want = (minutes * 60) / 72;
	return NICE_BUCKETS.find((b) => b >= want) ?? 3600;
}

export function bucketLabel(seconds: number): string {
	return seconds < 3600 ? `${seconds / 60}-minute buckets` : 'hourly buckets';
}

export interface Bucket extends Mix {
	at: number;
}

/** ClickHouse leaves out empty buckets; a quiet stretch must read as quiet,
 *  so every bucket in the window is laid down first. */
export function shapeVolume(
	rows: readonly LogVolumeBucket[],
	minutes: number,
	bucketSeconds: number,
	now: number,
): Bucket[] {
	const step = bucketSeconds * 1000;
	const last = Math.floor(now / step) * step;
	const first = Math.floor((now - minutes * 60_000) / step) * step + step;
	const byAt = new Map<number, Bucket>();
	for (let at = first; at <= last; at += step) byAt.set(at, { at, ...emptyMix() });
	for (const r of rows) {
		const at = parseTs(r.bucket);
		const n = r.cnt;
		if (!Number.isFinite(at) || n <= 0) continue;
		const slot = Math.floor(at / step) * step;
		let b = byAt.get(slot);
		if (!b) {
			if (slot < first || slot > last) continue;
			b = { at: slot, ...emptyMix() };
			byAt.set(slot, b);
		}
		add(b, toneOf(r.tone), n);
	}
	return [...byAt.values()].sort((a, b) => a.at - b.at);
}

/** A ceiling the axis can label in round numbers. */
export function niceMax(n: number): number {
	if (n <= 4) return 4;
	const mag = 10 ** Math.floor(Math.log10(n));
	const f = n / mag;
	const step = f <= 1 ? 1 : f <= 2 ? 2 : f <= 2.5 ? 2.5 : f <= 5 ? 5 : 10;
	return step * mag;
}

const TONES: readonly Tone[] = ['error', 'warn', 'info', 'other'];

/** Stacked bars in a 1000×200 box drawn without aspect, so the frame decides
 *  the size; labels live in HTML beside it so text never stretches. */
/** A ceiling that shows ordinary traffic: when one burst outweighs the
 *  ninetieth-percentile bucket fourfold it would flatten everything else, so
 *  the axis follows the usual load and the burst is cut, not hidden. */
export function volumeCeiling(buckets: readonly Bucket[]): { max: number; clipped: boolean } {
	const totals = buckets.map((b) => b.total).filter((n) => n > 0).sort((a, b) => a - b);
	const peak = totals.at(-1) ?? 0;
	if (totals.length < 8) return { max: niceMax(peak), clipped: false };
	const p90 = totals[Math.floor((totals.length - 1) * 0.9)];
	if (peak <= p90 * 4) return { max: niceMax(peak), clipped: false };
	return { max: niceMax(p90 * 2), clipped: true };
}

export function volumeSvg(buckets: readonly Bucket[]): { svg: string; max: number; clipped: boolean } {
	const W = 1000;
	const H = 200;
	const { max, clipped } = volumeCeiling(buckets);
	const slot = buckets.length ? W / buckets.length : W;
	const gap = Math.min(slot * 0.28, 6);
	const bw = Math.max(slot - gap, 0.6);
	const grid = [0.25, 0.5, 0.75, 1]
		.map((f) => `<line class="chx-vol__grid" x1="0" x2="${W}" y1="${(H - f * H).toFixed(1)}" y2="${(H - f * H).toFixed(1)}"/>`)
		.join('');
	const bars = buckets
		.map((b, i) => {
			let y = H;
			const x = (i * slot + gap / 2).toFixed(2);
			const segs = TONES.map((t) => {
				if (!b[t] || y <= 0) return '';
				const h = Math.min((b[t] / max) * H, y);
				y -= h;
				return `<rect class="chx-vol__seg" data-tone="${t}" x="${x}" y="${y.toFixed(2)}" width="${bw.toFixed(2)}" height="${h.toFixed(2)}"/>`;
			}).join('');
			const cut =
				b.total > max
					? `<rect class="chx-vol__cut" x="${x}" y="7" width="${bw.toFixed(2)}" height="3"/>`
					: '';
			return `<g class="chx-vol__bar" style="--i:${i}"${b.total > max ? ' data-cut' : ''}>${segs}${cut}</g>`;
		})
		.join('');
	return {
		svg: `<svg class="chx-vol__svg" viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" aria-hidden="true" focusable="false">${grid}<line class="chx-vol__base" x1="0" x2="${W}" y1="${H}" y2="${H}"/>${bars}</svg>`,
		max,
		clipped,
	};
}

export function axisTimes(buckets: readonly Bucket[], ticks = 5): { at: number; left: number }[] {
	if (buckets.length < 2) return [];
	const out: { at: number; left: number }[] = [];
	for (let k = 0; k < ticks; k++) {
		const i = Math.round((k * (buckets.length - 1)) / (ticks - 1));
		out.push({ at: buckets[i].at, left: ((i + 0.5) / buckets.length) * 100 });
	}
	return out;
}

export function timeTick(at: number, spanMinutes: number): string {
	const d = new Date(at);
	if (spanMinutes > 1440)
		return `${d.toLocaleDateString([], { weekday: 'short' })} ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}`;
	return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}

export function volumeTableHtml(buckets: readonly Bucket[], spanMinutes: number): string {
	return buckets
		.filter((b) => b.total > 0)
		.map(
			(b) =>
				`<tr><th scope="row">${esc(timeTick(b.at, spanMinutes))}</th><td>${fmt(b.error)}</td><td>${fmt(b.warn)}</td><td>${fmt(b.info)}</td><td>${fmt(b.other)}</td><td>${fmt(b.total)}</td></tr>`,
		)
		.join('');
}

export type ChipKey = 'ns' | 'svc' | 'pod' | 'level' | 'q' | 'time';

const CHIP_LABEL: Record<ChipKey, string> = {
	ns: 'Namespace',
	svc: 'Service',
	pod: 'Pod',
	level: 'Level',
	q: 'Search',
	time: 'Time',
};

/** Every filter narrowing the page, each removable on its own. */
export function filterChipsHtml(f: Filters): string {
	const keys: ChipKey[] = ['ns', 'svc', 'pod', 'level', 'q', 'time'];
	return keys
		.filter((k) => (k === 'time' ? f.from && f.to : f[k]))
		.map((k) => {
			const v =
				k === 'level'
					? (LEVELS.find((l) => l.id === f.level)?.label ?? f.level)
					: k === 'time'
						? `${timeTick(f.from * 1000, 0)}–${timeTick(f.to * 1000, 0)}`
						: f[k];
			return `<span class="chx-chip"><span class="chx-chip__k">${CHIP_LABEL[k]}</span><span class="chx-chip__v">${esc(v)}</span><button type="button" class="chx-chip__x" data-ch-unset="${k}" aria-label="Remove ${CHIP_LABEL[k].toLowerCase()} filter ${esc(v)}">×</button></span>`;
		})
		.join('');
}

const SEVERITY_TONE: Record<string, Tone> = { critical: 'error', error: 'error', warning: 'warn', info: 'info' };

/** Firing alerts, worst first, each able to scope the page to its namespace. */
export function alertsHtml(rows: readonly FiringAlert[], now: number): string {
	const rank = (s: string) => ['critical', 'error', 'warning', 'info'].indexOf(s.toLowerCase());
	return [...rows]
		.sort((a, b) => {
			const ra = rank(a.severity);
			const rb = rank(b.severity);
			return (ra < 0 ? 9 : ra) - (rb < 0 ? 9 : rb) || parseTs(a.starts_at) - parseTs(b.starts_at);
		})
		.map((a) => {
			const tone = SEVERITY_TONE[a.severity.toLowerCase()] ?? 'other';
			const since = parseTs(a.starts_at);
			const where = a.namespace
				? `<button type="button" class="chx-al__ns" data-ch-filter="ns" data-ns="${esc(a.namespace)}" data-value="${esc(a.namespace)}">${esc(a.namespace)}</button>`
				: '<span class="chx-al__ns chx-al__ns--none">cluster</span>';
			return `<li class="chx-al"><span class="chx-level" data-tone="${tone}">${esc(a.severity || 'none')}</span><span class="chx-al__name">${esc(a.alertname)}</span>${where}<time class="chx-al__since" datetime="${Number.isFinite(since) ? new Date(since).toISOString() : ''}">for ${ago(since, now).replace(' ago', '')}</time>${a.summary ? `<p class="chx-al__sum">${esc(a.summary)}</p>` : ''}</li>`;
		})
		.join('');
}
