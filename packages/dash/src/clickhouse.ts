import {
	ErrorGroupsResponseSchema,
	LogStatsResponseSchema,
	LogVolumeResponseSchema,
	RecentLogsResponseSchema,
	type ErrorGroup,
	type ErrorGroupsRequest,
	type LogLine,
	type LogStat,
	type LogStatsRequest,
	type LogVolumeBucket,
	type LogVolumeRequest,
	type RecentLogsRequest,
} from '@kbve/proto/clickhouse-schema';
import type { z } from 'zod';
import type { ClickHouseSummary } from './cards';
import type { DashGet } from './client';
import type { ServiceStatus } from './status';

/** kbve.clickhouse.v1 reads, one POST route each. */
export const CLICKHOUSE = '/dashboard/clickhouse/v1';

/** A read the proxy answered with something other than 2xx. */
export class ReadError extends Error {
	constructor(
		readonly status: number,
		message: string,
	) {
		super(message);
		this.name = 'ReadError';
	}
}

export class ForbiddenError extends ReadError {
	constructor() {
		super(403, 'Access restricted to indexed logs');
		this.name = 'ForbiddenError';
	}
}

/** POSTs `body` to `route` and parses the answer with `schema`; a 403 is a ForbiddenError. */
export async function postRead<S extends z.ZodType>(
	get: DashGet,
	route: string,
	body: object,
	schema: S,
	signal?: AbortSignal,
): Promise<z.infer<S>> {
	const resp = await get(`${CLICKHOUSE}/${route}`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify(body),
		signal,
	});
	if (resp.status === 403) throw new ForbiddenError();
	if (!resp.ok)
		throw new ReadError(resp.status, `ClickHouse ${route}: HTTP ${resp.status}`);
	return schema.parse(await resp.json());
}

export interface IndexedLogQuery {
	namespace?: string;
	podName?: string;
	service?: string;
	level?: string;
	search?: string;
	minutes?: number;
	limit?: number;
	/** Unix seconds; both set, they replace `minutes` with an exact window. */
	fromTs?: number;
	toTs?: number;
	hideHeartbeat?: boolean;
}

export async function fetchIndexedLogs(
	get: DashGet,
	query: IndexedLogQuery,
	signal?: AbortSignal,
): Promise<LogLine[]> {
	const req: RecentLogsRequest = {
		minutes: query.minutes ?? 60,
		limit: query.limit ?? 200,
	};
	if (query.namespace) req.pod_namespace = query.namespace;
	if (query.podName) req.pod_name = query.podName;
	if (query.service) req.service = query.service;
	if (query.level) req.level = query.level;
	if (query.search) req.search = query.search;
	if (query.fromTs && query.toTs) {
		req.from_ts = query.fromTs;
		req.to_ts = query.toTs;
	}
	if (query.hideHeartbeat) req.hide_heartbeat = true;
	return (await postRead(get, 'logs', req, RecentLogsResponseSchema, signal)).rows;
}

export interface StatsOptions {
	/** Counts the window this many minutes back, for comparison. */
	offset?: number;
	hideHeartbeat?: boolean;
}

export async function fetchStats(
	get: DashGet,
	minutes: number,
	opts: StatsOptions = {},
	signal?: AbortSignal,
): Promise<LogStat[]> {
	const req: LogStatsRequest = { minutes };
	if (opts.offset) req.offset_minutes = opts.offset;
	if (opts.hideHeartbeat) req.hide_heartbeat = true;
	return (await postRead(get, 'stats', req, LogStatsResponseSchema, signal)).rows;
}

/** A window's error groups; a failed read throws, where `fetchErrorGroups` answers null. */
export async function readErrorGroups(
	get: DashGet,
	minutes: number,
	namespace: string,
	signal?: AbortSignal,
): Promise<ErrorGroup[]> {
	const req: ErrorGroupsRequest = { minutes, limit: 100 };
	if (namespace) req.pod_namespace = namespace;
	return (await postRead(get, 'errors', req, ErrorGroupsResponseSchema, signal)).rows;
}

export async function fetchVolume(
	get: DashGet,
	minutes: number,
	bucketSeconds: number,
	namespace: string,
	hideHeartbeat: boolean,
	signal?: AbortSignal,
): Promise<LogVolumeBucket[]> {
	const req: LogVolumeRequest = { minutes, bucket_seconds: bucketSeconds };
	if (namespace) req.pod_namespace = namespace;
	if (hideHeartbeat) req.hide_heartbeat = true;
	return (await postRead(get, 'volume', req, LogVolumeResponseSchema, signal)).rows;
}

/** The last hour's logs for the Log Aggregation card. The cluster is never
 *  silent for an hour, so no line at all is null, not a quiet hour. */
export async function fetchLogSummary(
	get: DashGet,
): Promise<ClickHouseSummary | null> {
	try {
		const summary = { totalLogs: 0, errors: 0, warns: 0, namespaces: 0 };
		const namespaces = new Set<string>();
		for (const r of await fetchStats(get, 60)) {
			summary.totalLogs += r.cnt;
			if (r.level === 'error') summary.errors += r.cnt;
			if (r.level === 'warn') summary.warns += r.cnt;
			namespaces.add(r.pod_namespace);
		}
		if (summary.totalLogs === 0) return null;
		return { ...summary, namespaces: namespaces.size };
	} catch {
		return null;
	}
}

/** Errors are always arriving somewhere, so logs that arrive are all this card vouches for. */
export function logsStatus(_: ClickHouseSummary): ServiceStatus {
	return 'ok';
}
