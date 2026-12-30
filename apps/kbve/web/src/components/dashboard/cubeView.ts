import { esc } from './html';

export type RangeKey = '24h' | '7d' | '30d' | 'all';
export type Granularity = 'hour' | 'day' | 'week' | 'month';

export const RANGES: readonly (readonly [RangeKey, string])[] = [
	['24h', '24 hours'],
	['7d', '7 days'],
	['30d', '30 days'],
	['all', 'All time'],
];
export const DEFAULT_RANGE: RangeKey = '7d';
export const DASH = '—';

export interface CubeTimeDimension {
	dimension: string;
	granularity?: Granularity;
	dateRange?: string | [string, string];
}

export interface CubeQuery {
	measures?: string[];
	dimensions?: string[];
	timeDimensions?: CubeTimeDimension[];
	order?: Record<string, 'asc' | 'desc'>;
	limit?: number;
	timezone?: string;
}

export type CubeRow = Record<string, unknown>;

export type Part = 'logs' | 'services' | 'namespaces' | 'players' | 'signups';
export const PARTS: readonly Part[] = ['logs', 'services', 'namespaces', 'players', 'signups'];

export const num = (v: unknown): number => {
	const n = Number(v ?? 0);
	return Number.isFinite(n) ? n : 0;
};

// Cube answers buckets in the query's timezone with no offset, which
// Date.parse reads as local time: the same zone the query was asked in.
export const ms = (v: unknown): number => {
	if (v == null || v === '') return 0;
	const t = Date.parse(String(v));
	return Number.isFinite(t) ? t : 0;
};

export function rangeToDateRange(k: RangeKey): string | undefined {
	switch (k) {
		case '24h':
			return 'last 24 hours';
		case '7d':
			return 'last 7 days';
		case '30d':
			return 'last 30 days';
		case 'all':
			return undefined;
	}
}

export function granularityOf(k: RangeKey): Granularity {
	return k === '24h' ? 'hour' : k === 'all' ? 'week' : 'day';
}

export const RANGE_PHRASE: Record<RangeKey, string> = {
	'24h': 'in the last 24 hours',
	'7d': 'in the last 7 days',
	'30d': 'in the last 30 days',
	all: 'across all retained logs',
};

const TOP = 8;

export function queries(range: RangeKey, timezone: string): Record<Part, CubeQuery> {
	const dateRange = rangeToDateRange(range);
	const logTime: CubeTimeDimension = {
		dimension: 'ch_logs.timestamp',
		...(dateRange ? { dateRange } : {}),
	};
	const top = (dim: string): CubeQuery => ({
		measures: ['ch_logs.count'],
		dimensions: [dim],
		timeDimensions: [logTime],
		order: { 'ch_logs.count': 'desc' },
		limit: TOP,
		timezone,
	});
	return {
		logs: {
			measures: ['ch_logs.count'],
			dimensions: ['ch_logs.level'],
			timeDimensions: [{ ...logTime, granularity: granularityOf(range) }],
			order: { 'ch_logs.timestamp': 'asc' },
			timezone,
		},
		services: top('ch_logs.service'),
		namespaces: top('ch_logs.pod_namespace'),
		players: {
			measures: ['ch_mc_snapshots.count'],
			dimensions: ['pg_mc_player.player_name'],
			order: { 'ch_mc_snapshots.count': 'desc' },
			limit: TOP,
			timezone,
		},
		// Monthly and unbounded whatever the range: the user count and the
		// month-on-month change mean nothing over a partial window.
		signups: {
			measures: ['pg_users.count'],
			timeDimensions: [{ dimension: 'pg_users.created_at', granularity: 'month' }],
			order: { 'pg_users.created_at': 'asc' },
			timezone,
		},
	};
}

/** Whether a part follows the range control; the others are all-time. */
export const RANGED: Record<Part, boolean> = {
	logs: true,
	services: true,
	namespaces: true,
	players: false,
	signups: false,
};

export function fmtInt(v: number): string {
	const a = Math.abs(v);
	const sign = v < 0 ? '-' : '';
	if (a >= 1_000_000) return `${sign}${(a / 1_000_000).toFixed(1)}M`;
	if (a >= 10_000) return `${sign}${(a / 1_000).toFixed(1)}k`;
	return `${sign}${Math.round(a).toLocaleString('en-US')}`;
}

export function fmtPct(v: number): string {
	if (!Number.isFinite(v)) return DASH;
	return `${v < 10 ? v.toFixed(2) : v.toFixed(1)}%`;
}

export const LEVELS = ['error', 'warn', 'info', 'debug'] as const;

const levelOf = (raw: unknown): string => {
	const l = String(raw ?? '').toLowerCase();
	if (l === 'warning') return 'warn';
	return (LEVELS as readonly string[]).includes(l) ? l : 'other';
};

export interface Bucket {
	t: number;
	values: Record<string, number>;
	total: number;
}

export interface Stack {
	keys: string[];
	buckets: Bucket[];
	totals: Record<string, number>;
	total: number;
}

const timeOf = (r: CubeRow, field: string, gran?: Granularity) =>
	ms((gran && r[`${field}.${gran}`]) ?? r[field]);

/** Log lines per bucket, split by level, errors first so they sit on the baseline. */
export function logStack(rows: readonly CubeRow[], gran: Granularity): Stack {
	const byT = new Map<number, Bucket>();
	const totals: Record<string, number> = {};
	let total = 0;
	for (const r of rows) {
		const t = timeOf(r, 'ch_logs.timestamp', gran);
		if (!t) continue;
		const level = levelOf(r['ch_logs.level']);
		const v = num(r['ch_logs.count']);
		const b = byT.get(t) ?? { t, values: {}, total: 0 };
		b.values[level] = (b.values[level] ?? 0) + v;
		b.total += v;
		byT.set(t, b);
		totals[level] = (totals[level] ?? 0) + v;
		total += v;
	}
	const keys = [...LEVELS, 'other'].filter((k) => k in totals);
	return { keys, buckets: [...byT.values()].sort((a, b) => a.t - b.t), totals, total };
}

export function signupStack(rows: readonly CubeRow[]): Stack {
	const byT = new Map<number, Bucket>();
	let total = 0;
	for (const r of rows) {
		const t = timeOf(r, 'pg_users.created_at', 'month');
		if (!t) continue;
		const v = num(r['pg_users.count']);
		const b = byT.get(t) ?? { t, values: { signups: 0 }, total: 0 };
		b.values['signups']! += v;
		b.total += v;
		byT.set(t, b);
		total += v;
	}
	const buckets = [...byT.values()].sort((a, b) => a.t - b.t);
	return { keys: buckets.length ? ['signups'] : [], buckets, totals: { signups: total }, total };
}

export interface RankedRow {
	label: string;
	value: number;
}

export function ranked(rows: readonly CubeRow[], dim: string, measure: string): RankedRow[] {
	const by = new Map<string, number>();
	for (const r of rows) {
		const raw = r[dim];
		if (raw == null || raw === '') continue;
		const label = String(raw);
		by.set(label, (by.get(label) ?? 0) + num(r[measure]));
	}
	return [...by.entries()]
		.map(([label, value]) => ({ label, value }))
		.sort((a, b) => b.value - a.value || a.label.localeCompare(b.label));
}

export const RANK_SOURCE: Record<'services' | 'namespaces' | 'players', [string, string]> = {
	services: ['ch_logs.service', 'ch_logs.count'],
	namespaces: ['ch_logs.pod_namespace', 'ch_logs.count'],
	players: ['pg_mc_player.player_name', 'ch_mc_snapshots.count'],
};

export function rankedHtml(rows: readonly RankedRow[]): string {
	const max = Math.max(1, ...rows.map((r) => r.value));
	return rows
		.map(
			(r) =>
				`<li class="cb-rank"><span class="cb-rank__label" title="${esc(r.label)}">${esc(r.label)}</span><span class="cb-rank__value">${esc(fmtInt(r.value))}</span><span class="cb-rank__bar" style="--cb-w:${((r.value / max) * 100).toFixed(1)}%" aria-hidden="true"></span></li>`,
		)
		.join('');
}

export function legendHtml(stack: Stack): string {
	return stack.keys
		.map(
			(k) =>
				`<li class="cb-legend__item" data-level="${esc(k)}"><span class="cb-legend__swatch" aria-hidden="true"></span>${esc(k)} <span class="cb-legend__n">${esc(fmtInt(stack.totals[k] ?? 0))}</span></li>`,
		)
		.join('');
}

const monthStart = (now: number, back = 0) => {
	const d = new Date(now);
	return new Date(d.getFullYear(), d.getMonth() - back, 1).getTime();
};

export const monthName = (t: number, long = false) =>
	new Date(t).toLocaleDateString('en-US', { month: long ? 'long' : 'short' });

export interface SignupSummary {
	users: number;
	thisMonth: number;
	lastMonth: number;
	delta: number;
	thisLabel: string;
	lastLabel: string;
}

// Matched against the calendar rather than the last two buckets: a month
// with no signups has no bucket, and the last two would then compare the
// wrong months.
export function signupSummary(stack: Stack, now: number): SignupSummary {
	const cur = monthStart(now);
	const prev = monthStart(now, 1);
	const at = (t: number) => stack.buckets.find((b) => b.t === t)?.total ?? 0;
	const thisMonth = at(cur);
	const lastMonth = at(prev);
	return {
		users: stack.total,
		thisMonth,
		lastMonth,
		delta: thisMonth - lastMonth,
		thisLabel: monthName(cur),
		lastLabel: monthName(prev),
	};
}

export type StatId = 'errors' | 'rate' | 'users' | 'delta';
export interface Stat {
	value: string;
	note: string;
	tone?: 'ok' | 'warn' | 'crit';
}

export interface StatInput {
	logs: Stack | null;
	logsError: boolean;
	signups: Stack | null;
	signupsError: boolean;
	range: RangeKey;
	now: number;
}

export function stats(s: StatInput): Record<StatId, Stat> {
	const busy = (failed: boolean): Stat => ({
		value: failed ? DASH : '…',
		note: failed ? 'Could not load' : '',
	});
	const out = {} as Record<StatId, Stat>;
	const phrase = RANGE_PHRASE[s.range];
	if (!s.logs) {
		out.errors = busy(s.logsError);
		out.rate = busy(s.logsError);
	} else {
		const errors = s.logs.totals['error'] ?? 0;
		const total = s.logs.total;
		out.errors = {
			value: fmtInt(errors),
			note: total ? `Of ${fmtInt(total)} log lines ${phrase}` : `No log lines ${phrase}`,
			tone: errors ? 'crit' : undefined,
		};
		out.rate = total
			? { value: fmtPct((errors / total) * 100), note: `Error lines over every level ${phrase}` }
			: { value: DASH, note: 'Nothing logged to measure' };
	}
	if (!s.signups) {
		out.users = busy(s.signupsError);
		out.delta = busy(s.signupsError);
	} else {
		const sum = signupSummary(s.signups, s.now);
		out.users = { value: fmtInt(sum.users), note: 'Accounts signed up, all time' };
		out.delta = {
			value: `${sum.delta > 0 ? '+' : ''}${fmtInt(sum.delta)}`,
			note: `${sum.thisLabel} so far (${fmtInt(sum.thisMonth)}) against ${sum.lastLabel} (${fmtInt(sum.lastMonth)})`,
		};
	}
	return out;
}

/** Hero sparkline: the shape of monthly signups, no axes. */
export function sparkSvg(values: readonly number[], w = 240, h = 56): string {
	if (values.length < 2) return '';
	const max = Math.max(1, ...values);
	const step = w / (values.length - 1);
	const pts = values.map((v, i) => `${(i * step).toFixed(1)} ${(h - 2 - (v / max) * (h - 4)).toFixed(1)}`);
	const line = `M${pts.join('L')}`;
	return `<svg class="cb-spark" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" aria-hidden="true"><path class="cb-spark__area" d="${line}L${w} ${h}L0 ${h}Z"/><path class="cb-spark__line" d="${line}" vector-effect="non-scaling-stroke"/></svg>`;
}

export function bucketLabel(t: number, gran: Granularity, full = false): string {
	const d = new Date(t);
	switch (gran) {
		case 'hour': {
			const hh = `${String(d.getHours()).padStart(2, '0')}:00`;
			return full ? `${d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' })}, ${hh}` : hh;
		}
		case 'day':
			return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
		case 'week':
			return `Week of ${d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' })}`;
		case 'month':
			return d.toLocaleDateString('en-US', { month: 'short', year: 'numeric' });
	}
}

export const PER: Record<Granularity, string> = {
	hour: 'per hour',
	day: 'per day',
	week: 'per week',
	month: 'per month',
};
