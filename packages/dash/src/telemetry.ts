import type { z } from 'zod';
import {
	ClientErrorEventsResponseSchema,
	ClientErrorGroupsResponseSchema,
	ClientPerfResponseSchema,
	ClientProductResponseSchema,
	ClientRecentResponseSchema,
	type ClientErrorEventsRequest,
	type ClientErrorGroupsRequest,
	type ClientPerfRequest,
	type ClientPerfRow,
	type ClientProductRequest,
	type ClientRecentRequest,
} from '@kbve/proto/clickhouse-schema';
import type { TelemetrySummary } from './cards';
import type { DashGet } from './client';
import { ReadError } from './clickhouse';

/** The metrics service, asked directly: it checks the same staff role the proxy would. */
export const METRICS_ORIGIN = 'https://metrics.kbve.com';

/** A `DashGet` whose paths are the metrics service's own, `/api/v1/...`. */
export type MetricsGet = DashGet;

export class TelemetryAuthError extends ReadError {
	constructor(override readonly status: 401 | 403) {
		super(status, status === 401 ? 'Sign in to read telemetry' : 'Staff access required');
		this.name = 'TelemetryAuthError';
	}
}

async function read<S extends z.ZodType>(
	get: MetricsGet,
	path: string,
	params: object,
	schema: S,
	signal?: AbortSignal,
): Promise<z.infer<S>> {
	const q = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) if (v !== undefined && v !== null && v !== '') q.set(k, String(v));
	const resp = await get(`${path}?${q}`, { signal });
	if (resp.status === 401 || resp.status === 403) throw new TelemetryAuthError(resp.status);
	if (!resp.ok) throw new ReadError(resp.status, `Telemetry API error: ${resp.status}`);
	return schema.parse(await resp.json());
}

/** How many issues are asked for; an answer this long may have left some out. */
export const GROUPS_LIMIT = 200;

export const fetchGroups = async (get: MetricsGet, sinceHours: number, signal?: AbortSignal) => {
	const q: ClientErrorGroupsRequest = { since_hours: sinceHours, limit: GROUPS_LIMIT };
	return (await read(get, '/api/v1/groups', q, ClientErrorGroupsResponseSchema, signal)).groups;
};

export const fetchPerf = async (get: MetricsGet, sinceHours: number, signal?: AbortSignal) => {
	const q: ClientPerfRequest = { since_hours: sinceHours, limit: 100 };
	return (await read(get, '/api/v1/perf', q, ClientPerfResponseSchema, signal)).perf;
};

export const fetchEvents = async (get: MetricsGet, fingerprint: string, project: string, signal?: AbortSignal) => {
	const q: ClientErrorEventsRequest = { fingerprint, project, limit: 50 };
	return (await read(get, '/api/v1/events', q, ClientErrorEventsResponseSchema, signal)).events;
};

export const fetchPerfByRenderer = async (get: MetricsGet, sinceHours: number, project: string, signal?: AbortSignal) => {
	const q: ClientPerfRequest = { since_hours: sinceHours, project, by: 'renderer', limit: 100 };
	return (await read(get, '/api/v1/perf', q, ClientPerfResponseSchema, signal)).perf;
};

export const fetchProduct = async (get: MetricsGet, sinceHours: number, project: string, signal?: AbortSignal) => {
	const q: ClientProductRequest = { since_hours: sinceHours, project, limit: 100 };
	return (await read(get, '/api/v1/product', q, ClientProductResponseSchema, signal)).product;
};

export const fetchRecent = async (
	get: MetricsGet,
	project: string,
	name: string,
	sinceHours: number,
	signal?: AbortSignal,
) => {
	const q: ClientRecentRequest = { project, name, since_hours: sinceHours, limit: 30 };
	return (await read(get, '/api/v1/product/recent', q, ClientRecentResponseSchema, signal)).recent;
};

export type Rating = 'good' | 'ni' | 'poor';

/** Google's Core Web Vitals bands, judged at p75 as the field data is. */
export const VITALS = [
	{ id: 'lcp', label: 'Largest contentful paint', short: 'LCP', unit: 'ms', good: 2500, poor: 4000 },
	{ id: 'inp', label: 'Interaction to next paint', short: 'INP', unit: 'ms', good: 200, poor: 500 },
	{ id: 'cls', label: 'Cumulative layout shift', short: 'CLS', unit: '', good: 0.1, poor: 0.25 },
	{ id: 'fcp', label: 'First contentful paint', short: 'FCP', unit: 'ms', good: 1800, poor: 3000 },
	{ id: 'ttfb', label: 'Time to first byte', short: 'TTFB', unit: 'ms', good: 800, poor: 1800 },
] as const;

export type VitalId = (typeof VITALS)[number]['id'];

export function rate(id: VitalId, value: number): Rating {
	const v = VITALS.find((x) => x.id === id)!;
	return value <= v.good ? 'good' : value <= v.poor ? 'ni' : 'poor';
}

export interface Vital {
	id: VitalId;
	p50: number;
	p75: number;
	p95: number;
	samples: number;
	rating: Rating;
}

/** One reading per metric: projects are summed by samples so a quiet project
 *  does not outvote a busy one. */
export function shapeVitals(rows: readonly ClientPerfRow[], projects: readonly string[] | null): Vital[] {
	return VITALS.flatMap((v) => {
		const rs = rows.filter((r) => r.metric === v.id && (!projects || projects.includes(r.project)));
		const samples = rs.reduce((n, r) => n + (Number(r.samples) || 0), 0);
		if (!samples) return [];
		const w = (k: 'p50' | 'p75' | 'p95') =>
			rs.reduce((n, r) => n + (Number(r[k]) || 0) * (Number(r.samples) || 0), 0) / samples;
		const p75 = w('p75');
		return [{ id: v.id, p50: w('p50'), p75, p95: w('p95'), samples, rating: rate(v.id, p75) }];
	});
}

const CARD_HOURS = 24;

/** The last day for the Frontend health card; null when a read failed. A day with
 *  neither an error nor a page view is ingestion standing still, so null too. */
export async function fetchTelemetrySummary(get: MetricsGet): Promise<TelemetrySummary | null> {
	try {
		const [groups, perf] = await Promise.all([fetchGroups(get, CARD_HOURS), fetchPerf(get, CARD_HOURS)]);
		if (!groups.length && !perf.length) return null;
		const vitals = shapeVitals(perf, ['astro-kbve']);
		const p75 = (id: VitalId) => vitals.find((v) => v.id === id)?.p75 ?? null;
		return {
			issues: groups.length,
			events: groups.reduce((n, g) => n + (Number(g.events) || 0), 0),
			capped: groups.length >= GROUPS_LIMIT,
			lcp: p75('lcp'),
			inp: p75('inp'),
		};
	} catch {
		return null;
	}
}

/** Errors are always arriving, so telemetry that arrives is all this card vouches for. */
export function telemetryStatus(_: TelemetrySummary): 'ok' {
	return 'ok';
}
