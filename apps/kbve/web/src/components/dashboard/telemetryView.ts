import type {
	ClientErrorEvent,
	ClientErrorGroup,
	ClientPerfRow,
	ClientProductRow,
	ClientRecentEvent,
} from '@kbve/proto/clickhouse-schema';
import { VITALS, type Rating, type Vital, type VitalId } from '@kbve/dash';
import { ago, fmt, parseTs } from './clickhouseView';
import { esc } from './html';

export { VITALS, rate, shapeVitals, type Rating, type Vital, type VitalId } from '@kbve/dash';

export const DASH = '—';

export const RANGES = [
	{ id: '24h', label: '24h', hours: 24 },
	{ id: '3d', label: '3d', hours: 72 },
	{ id: '7d', label: '7d', hours: 168 },
	{ id: '30d', label: '30d', hours: 720 },
] as const;

export type RangeId = (typeof RANGES)[number]['id'];
export const DEFAULT_RANGE: RangeId = '7d';
export const hoursOf = (id: RangeId) => RANGES.find((r) => r.id === id)?.hours ?? 168;

export const RATING_LABEL: Record<Rating, string> = {
	good: 'Good',
	ni: 'Needs improvement',
	poor: 'Poor',
};

/** Seconds past a second, milliseconds under, CLS as its own unitless score. */
export function vitalText(id: VitalId, value: number): string {
	if (!Number.isFinite(value)) return DASH;
	if (id === 'cls') return value.toFixed(value < 0.1 ? 3 : 2);
	return value >= 1000 ? `${(value / 1000).toFixed(2)} s` : `${Math.round(value)} ms`;
}

/** Where p75 sits on a track running good → poor, with the bands' edges. */
export function vitalTrack(id: VitalId, p75: number): { at: number; good: number; poor: number } {
	const v = VITALS.find((x) => x.id === id)!;
	const end = v.poor * 1.5;
	const pos = (n: number) => Math.min(Math.max(n / end, 0), 1) * 100;
	return { at: pos(p75), good: pos(v.good), poor: pos(v.poor) };
}

export function vitalsHtml(vitals: readonly Vital[]): string {
	return vitals
		.map((v) => {
			const def = VITALS.find((x) => x.id === v.id)!;
			const t = vitalTrack(v.id, v.p75);
			return `<li class="tel-vital" data-rating="${v.rating}"><span class="tel-vital__short">${def.short}</span><span class="tel-vital__name">${def.label}</span><span class="tel-vital__p75">${vitalText(v.id, v.p75)}</span><span class="tel-vital__rating">${RATING_LABEL[v.rating]}</span><span class="tel-vital__track" style="--good:${t.good.toFixed(1)}%;--poor:${t.poor.toFixed(1)}%" aria-hidden="true"><span class="tel-vital__mark" style="left:${t.at.toFixed(1)}%"></span></span><span class="tel-vital__spread">p50 ${vitalText(v.id, v.p50)}, p95 ${vitalText(v.id, v.p95)}, ${fmt(v.samples)} samples</span></li>`;
		})
		.join('');
}

export interface Issue extends ClientErrorGroup {
	count: number;
	hit: number;
	first: number;
	last: number;
	isNew: boolean;
}

/** Busiest first; an issue that began inside the window counts as new. */
export function shapeIssues(
	rows: readonly ClientErrorGroup[],
	hours: number,
	now: number,
	projects: readonly string[] | null,
): Issue[] {
	return rows
		.filter((r) => !projects || projects.includes(r.project))
		.map((r) => {
			const first = parseTs(r.first_seen);
			return {
				...r,
				count: Number(r.events) || 0,
				hit: Number(r.sessions) || 0,
				first,
				last: parseTs(r.last_seen),
				isNew: Number.isFinite(first) && now - first < hours * 3_600_000 * 0.9,
			};
		})
		.sort((a, b) => b.hit - a.hit || b.count - a.count || b.last - a.last);
}

export function issueRowsHtml(issues: readonly Issue[], open: string, now: number): string {
	return issues
		.map((i) => {
			const on = i.fingerprint === open;
			return `<li class="tel-issue" data-fp="${esc(i.fingerprint)}"${on ? ' data-open' : ''}${i.isNew ? ' data-new' : ''}><button type="button" class="tel-issue__pick" data-tel-open="${esc(i.fingerprint)}" aria-expanded="${on}"><span class="tel-issue__type">${esc(i.error_type || 'Error')}</span><span class="tel-issue__msg">${esc(i.sample_message || '(no message)')}</span><span class="tel-issue__meta">${i.isNew ? `<span class="chx-badge chx-badge--new">New</span>` : ''}<span>${esc(i.project)}</span><span>first ${ago(i.first, now)}</span><span>last ${ago(i.last, now)}</span></span><span class="tel-issue__n"><b>${fmt(i.count)}</b> events</span><span class="tel-issue__n"><b>${fmt(i.hit)}</b> sessions</span></button><div class="tel-issue__detail" data-tel-detail="${esc(i.fingerprint)}"></div></li>`;
		})
		.join('');
}

/** A browser and its major version from a user agent: enough to group by,
 *  without a parser that has to know every engine. */
export function browserOf(ua: string): string {
	const m =
		/Edg\/(\d+)/.exec(ua) ? ['Edge', /Edg\/(\d+)/.exec(ua)![1]]
		: /OPR\/(\d+)/.exec(ua) ? ['Opera', /OPR\/(\d+)/.exec(ua)![1]]
		: /Firefox\/(\d+)/.exec(ua) ? ['Firefox', /Firefox\/(\d+)/.exec(ua)![1]]
		: /Chrome\/(\d+)/.exec(ua) ? ['Chrome', /Chrome\/(\d+)/.exec(ua)![1]]
		: /Version\/(\d+)[^ ]* (Mobile\/\S+ )?Safari/.exec(ua) ? ['Safari', /Version\/(\d+)/.exec(ua)![1]]
		: null;
	if (!m) return ua ? 'Other' : DASH;
	const mobile = /Mobile|Android|iPhone|iPad/.test(ua) ? ' mobile' : '';
	return `${m[0]} ${m[1]}${mobile}`;
}

export interface Crumb {
	at?: number | string;
	message?: string;
	category?: string;
	type?: string;
	data?: unknown;
}

export function crumbsOf(extra: string): Crumb[] {
	try {
		const parsed = JSON.parse(extra || '{}') as { breadcrumbs?: unknown };
		return Array.isArray(parsed.breadcrumbs) ? (parsed.breadcrumbs as Crumb[]).slice(-20) : [];
	} catch {
		return [];
	}
}

/** Bundles named for a library or the runtime (kbve.com serves them from
 *  /_kbve/ and /_astro/ alike); the site's own chunks carry their own names. */
const VENDOR_FRAME =
	/node_modules|<anonymous>|native code|\/_(?:kbve|astro)\/(?:client|scheduler|vendor|react[\w-]*|three[\w.-]*|jsx-runtime|preact[\w-]*|index)\.[\w-]+\.js/;

/** Frames from the site's own bundles read first; vendor frames recede. */
export function stackHtml(stack: string): string {
	if (!stack) return `<p class="tel-muted">No stack was sent with this event.</p>`;
	return `<ol class="tel-stack">${stack
		.split('\n')
		.filter((l) => l.trim())
		.map((l) => {
			const vendor = VENDOR_FRAME.test(l);
			return `<li${vendor ? ' data-vendor' : ''}>${esc(l.trim())}</li>`;
		})
		.join('')}</ol>`;
}

/** Share of events per value, busiest first, for the facets beside an event. */
export function tally(values: readonly string[], top = 4): { v: string; n: number; pct: number }[] {
	const m = new Map<string, number>();
	for (const v of values) m.set(v, (m.get(v) ?? 0) + 1);
	return [...m.entries()]
		.sort((a, b) => b[1] - a[1])
		.slice(0, top)
		.map(([v, n]) => ({ v, n, pct: Math.round((n / (values.length || 1)) * 100) }));
}

export function pathOf(url: string): string {
	try {
		return new URL(url).pathname || '/';
	} catch {
		return url || DASH;
	}
}

export function eventHtml(events: readonly ClientErrorEvent[], index: number, now: number): string {
	if (!events.length) return `<p class="tel-muted">No events kept for this issue.</p>`;
	const e = events[Math.min(index, events.length - 1)];
	const at = parseTs(e.timestamp);
	const facet = (title: string, values: string[]) =>
		`<div class="tel-facet"><span class="tel-facet__title">${title}</span><ul>${tally(values)
			.map((t) => `<li><span class="tel-facet__v">${esc(t.v || DASH)}</span><span class="tel-facet__bar" style="--pct:${t.pct}%"></span><span class="tel-facet__n">${t.pct}%</span></li>`)
			.join('')}</ul></div>`;
	const crumbs = crumbsOf(e.extra);
	const crumbsBlock = crumbs.length
		? `<ol class="tel-crumbs">${crumbs
				.map((c) => `<li><span class="tel-crumbs__cat">${esc(c.category || c.type || 'log')}</span><span>${esc(c.message ?? JSON.stringify(c.data ?? ''))}</span></li>`)
				.join('')}</ol>`
		: `<p class="tel-muted">No breadcrumbs on this event.</p>`;
	return `<div class="tel-event">
<div class="tel-event__nav"><button type="button" class="chx-act" data-tel-step="-1"${index <= 0 ? ' disabled' : ''}>Newer</button><span>Event ${index + 1} of ${events.length} kept</span><button type="button" class="chx-act" data-tel-step="1"${index >= events.length - 1 ? ' disabled' : ''}>Older</button></div>
<dl class="tel-event__facts">${[
		['When', `${ago(at, now)} (${e.timestamp} UTC)`],
		['Page', pathOf(e.url)],
		['Browser', browserOf((e as { user_agent?: string }).user_agent ?? '')],
		['Release', e.release || 'not sent'],
		['Environment', e.environment || DASH],
		['Handled', Number(e.handled) ? 'Yes, caught and reported' : 'No, reached the window'],
	]
		.map(([k, v]) => `<div><dt>${k}</dt><dd>${esc(v)}</dd></div>`)
		.join('')}</dl>
<p class="tel-event__msg">${esc(e.error_type || 'Error')}: ${esc(e.message || '')}</p>
<h4 class="tel-h">Stack</h4>${stackHtml(e.stack)}
<h4 class="tel-h">What happened before</h4>${crumbsBlock}
<div class="tel-facets">${facet('Pages', events.map((x) => pathOf(x.url)))}${facet('Browsers', events.map((x) => browserOf((x as { user_agent?: string }).user_agent ?? '')))}${facet('Releases', events.map((x) => x.release || 'not sent'))}</div>
</div>`;
}

export interface Filters {
	range: RangeId;
	product: string;
	open: string;
	/** The game event whose newest occurrences are listed. */
	event: string;
}

const RANGE_IDS = new Set<string>(RANGES.map((r) => r.id));

export function readFilters(search: string): Filters {
	const p = new URLSearchParams(search);
	const range = p.get('range') ?? '';
	const open = p.get('issue') ?? '';
	return {
		range: (RANGE_IDS.has(range) ? range : DEFAULT_RANGE) as RangeId,
		product: (p.get('product') ?? PRODUCTS[0].id).slice(0, 64),
		open: /^[0-9a-f]{8,64}$/.test(open) ? open : '',
		event: (p.get('event') ?? '').slice(0, 128),
	};
}

export function writeFilters(f: Filters): string {
	const p = new URLSearchParams();
	if (f.range !== DEFAULT_RANGE) p.set('range', f.range);
	if (f.product && f.product !== PRODUCTS[0].id) p.set('product', f.product);
	if (f.open) p.set('issue', f.open);
	if (f.event) p.set('event', f.event);
	const s = p.toString();
	return s ? `?${s}` : '';
}

// Products: the sites and the games, each made of the projects that report
// for it. A project nobody listed yet still gets a tab of its own.
export interface Product {
	id: string;
	label: string;
	projects: string[];
	/** The game project whose frames and events the game panels read. */
	game?: string;
}

export const PRODUCTS: readonly Product[] = [
	{ id: 'kbve', label: 'kbve.com', projects: ['astro-kbve'] },
	{ id: 'rareicon', label: 'Rareicon', projects: ['rareicon-web', 'rareicon'], game: 'rareicon' },
];

export function productsFor(seen: readonly string[]): Product[] {
	const known = new Set(PRODUCTS.flatMap((p) => p.projects));
	const extra = [...new Set(seen)].filter((p) => p && !known.has(p)).sort();
	return [...PRODUCTS, ...extra.map((p) => ({ id: p, label: p, projects: [p] }))];
}

export const inProduct = (product: Product | undefined, project: string) =>
	!product || product.projects.includes(project);

/** A game's per-window frame statistics, in milliseconds. */
export const FRAME_METRICS = [
	{ id: 'frame_p50', label: 'Median frame' },
	{ id: 'frame_p95', label: '95th percentile frame' },
	{ id: 'frame_p99', label: '99th percentile frame' },
	{ id: 'frame_max', label: 'Worst frame' },
] as const;

/** 120 Hz is the game's own target (an 8.3 ms frame); 60 Hz is the floor. */
export const FRAME_BUDGET = { fast: 1000 / 120, floor: 1000 / 60 };

export function frameRating(ms: number): Rating {
	return ms <= FRAME_BUDGET.fast ? 'good' : ms <= FRAME_BUDGET.floor ? 'ni' : 'poor';
}

const ms = (n: number) => (Number.isFinite(n) ? `${n < 10 ? n.toFixed(1) : Math.round(n)} ms` : DASH);

/** Each window statistic read as its typical (p50 across windows) and its
 *  bad day (p95 across windows). */
export function framesHtml(rows: readonly ClientPerfRow[], game: string): string {
	const own = rows.filter((r) => r.project === game);
	const lines = FRAME_METRICS.flatMap((m) => {
		const r = own.find((x) => x.metric === m.id);
		if (!r) return [];
		const typical = Number(r.p50);
		const bad = Number(r.p95);
		const rating = frameRating(typical);
		return [
			`<li class="tel-frame" data-rating="${rating}"><span class="tel-frame__name">${m.label}</span><span class="tel-frame__v">${ms(typical)}</span><span class="tel-frame__bad">bad windows ${ms(bad)}</span><span class="tel-vital__rating" style="--rate:var(--tel-${rating})">${rating === 'good' ? 'Within 120 Hz' : rating === 'ni' ? 'Within 60 Hz' : 'Over 60 Hz'}</span><span class="tel-frame__n">${fmt(Number(r.samples) || 0)} windows</span></li>`,
		];
	});
	const hitch = own.find((x) => x.metric === 'hitch');
	if (hitch)
		lines.push(
			`<li class="tel-frame" data-rating="${frameRating(Number(hitch.p50))}"><span class="tel-frame__name">Hitches</span><span class="tel-frame__v">${fmt(Number(hitch.samples) || 0)}</span><span class="tel-frame__bad">typically ${ms(Number(hitch.p50))}, worst ${ms(Number(hitch.p95))}</span><span class="tel-vital__rating" style="--rate:var(--tel-poor)">Over budget</span><span class="tel-frame__n">${fmt(Number(hitch.sessions) || 0)} sessions</span></li>`,
		);
	return lines.join('');
}

export function renderersHtml(rows: readonly ClientPerfRow[], game: string): string {
	const p95 = rows.filter((r) => r.project === game && r.metric === 'frame_p95');
	const total = p95.reduce((n, r) => n + (Number(r.samples) || 0), 0);
	return p95
		.sort((a, b) => Number(b.samples) - Number(a.samples))
		.map((r) => {
			const v = Number(r.p50);
			const share = total ? Math.round(((Number(r.samples) || 0) / total) * 100) : 0;
			return `<li class="tel-renderer" data-rating="${frameRating(v)}"><span class="tel-renderer__name">${esc(r.renderer ?? '')}</span><span class="tel-facet__bar" style="--pct:${share}%"></span><span class="tel-renderer__share">${share}% of windows</span><span class="tel-renderer__v">p95 frame ${ms(v)}</span></li>`;
		})
		.join('');
}

export const EVENT_LABEL: Record<string, string> = {
	walker_halted: 'Server: a walker stopped short of its goal',
	walker_halted_dropped: 'Server: stalls dropped past the report cap',
	tick_time: 'Server: tick timing',
	play_load_failed: 'Player: the game failed to load',
	feedback: 'Player: "something looks wrong"',
};

export function gameEventsHtml(rows: readonly ClientProductRow[], game: string, open: string, now: number): string {
	return rows
		.filter((r) => r.project === game)
		.sort((a, b) => Number(b.events) - Number(a.events))
		.map((r) => {
			const on = r.name === open;
			return `<li class="tel-gev" data-name="${esc(r.name)}"${on ? ' data-open' : ''}><button type="button" class="tel-gev__pick" data-tel-event="${esc(r.name)}" aria-expanded="${on}"><span class="tel-gev__name">${esc(r.name)}</span><span class="tel-gev__what">${esc(EVENT_LABEL[r.name] ?? '')}</span><span class="tel-issue__n"><b>${fmt(Number(r.events) || 0)}</b> events</span><span class="tel-issue__n"><b>${fmt(Number(r.sessions) || 0)}</b> sessions</span><span class="tel-gev__last">last ${ago(parseTs(r.last_seen), now)}</span></button><div class="tel-gev__recent" data-tel-recent="${esc(r.name)}"></div></li>`;
		})
		.join('');
}

/** An event's extra as key and value pairs, nested values as compact json. */
export function extraPairs(extra: string): [string, string][] {
	try {
		const o = JSON.parse(extra || '{}') as Record<string, unknown>;
		return Object.entries(o)
			.filter(([k]) => k !== 'breadcrumbs')
			.slice(0, 12)
			.map(([k, v]) => [k, typeof v === 'string' ? v : JSON.stringify(v)]);
	} catch {
		return extra ? [['extra', extra]] : [];
	}
}

export function recentHtml(rows: readonly ClientRecentEvent[], now: number): string {
	if (!rows.length) return `<p class="tel-muted">No events of this kind in the window.</p>`;
	return `<ol class="tel-recent">${rows
		.map((r) => {
			const pairs = extraPairs(r.extra)
				.map(([k, v]) => `<span class="tel-kv"><span class="tel-kv__k">${esc(k)}</span><span class="tel-kv__v">${esc(v.length > 120 ? `${v.slice(0, 117)}…` : v)}</span></span>`)
				.join('');
			return `<li><span class="tel-recent__when">${ago(parseTs(r.timestamp), now)}</span><span class="tel-recent__rel">${esc(r.release || 'no release')}</span><span class="tel-recent__kv">${pairs || '<span class="tel-muted">no detail</span>'}</span></li>`;
		})
		.join('')}</ol>`;
}
