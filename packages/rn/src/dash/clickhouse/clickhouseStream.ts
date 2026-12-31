import {
	LogStatsResponseSchema,
	RecentLogsResponseSchema,
	type LogLine,
	type LogStatsRequest,
	type RecentLogsRequest,
} from '@kbve/proto/clickhouse-schema';
import { createStreamSource } from '../createStreamSource';
import type {
	StreamControl,
	SavedView,
	StreamParams,
	StreamStore,
} from '../types';
import { chRead } from './chRead';
import { normalize } from './logItem';
import type { LogItem } from './logItem';

export interface ClickHouseStreamOptions {
	getToken: () => Promise<string | null>;
	baseUrl?: string;
	pollMs?: number;
}

const num = (v: unknown) => (typeof v === 'number' ? v : undefined);
const str = (v: unknown) => (typeof v === 'string' && v !== '' ? v : undefined);

function logsRequest(params: StreamParams): RecentLogsRequest {
	return {
		minutes: num(params['minutes']),
		limit: num(params['limit']),
		pod_namespace: str(params['pod_namespace']),
		service: str(params['service']),
		level: str(params['level']),
		search: str(params['search']),
	};
}

export interface StatsTotals {
	total: number;
	errors: number;
	warnings: number;
}

export function buildStatsTotals(meta: unknown): StatsTotals {
	const parsed = LogStatsResponseSchema.safeParse(meta);
	const rows = parsed.success ? parsed.data.rows : [];
	let total = 0,
		errors = 0,
		warnings = 0;
	for (const r of rows) {
		total += r.cnt;
		const lvl = r.level.toLowerCase();
		if (lvl === 'error') errors += r.cnt;
		else if (lvl === 'warn' || lvl === 'warning') warnings += r.cnt;
	}
	return { total, errors, warnings };
}

export const CH_CONTROLS: readonly StreamControl[] = [
	{
		kind: 'segmented',
		param: 'minutes',
		options: [
			{ label: '6h', value: 360 },
			{ label: '12h', value: 720 },
			{ label: '24h', value: 1440 },
			{ label: '72h', value: 4320 },
			{ label: 'ALL', value: 0 },
		],
	},
	{
		kind: 'select',
		param: 'pod_namespace',
		placeholder: 'namespace',
		optionsFromMeta: (m) => {
			const parsed = LogStatsResponseSchema.safeParse(m);
			const rows = parsed.success ? parsed.data.rows : [];
			const set = [
				...new Set(
					rows
						.map((r) => r.pod_namespace)
						.filter(Boolean) as string[],
				),
			].sort();
			return [
				{ label: 'all namespaces', value: '' },
				...set.map((v) => ({ label: v, value: v })),
			];
		},
	},
	{ kind: 'search', param: 'search', placeholder: 'filter message…' },
];

export const CH_DEFAULT_VIEWS: SavedView[] = [
	{
		id: 'errors-24h',
		name: 'Errors · 24h',
		params: { minutes: 1440, level: 'error', limit: 500 },
		seeded: true,
	},
	{
		id: 'all-6h',
		name: 'All · 6h',
		params: { minutes: 360, limit: 500 },
		seeded: true,
	},
	{
		id: 'warnings-24h',
		name: 'Warnings · 24h',
		params: { minutes: 1440, level: 'warn', limit: 500 },
		seeded: true,
	},
];

export function createClickHouseStream(
	opts: ClickHouseStreamOptions,
): StreamStore<LogItem> {
	const { getToken, baseUrl = '', pollMs = 30_000 } = opts;
	return createStreamSource<LogLine, LogItem>({
		key: 'clickhouse:logs',
		pollMs,
		cacheTtlMs: 60_000,
		initialParams: { minutes: 360, limit: 500 },
		defaultViews: CH_DEFAULT_VIEWS,
		id: (it) => it.id,
		signature: (it) => `${it.timestamp}|${it.level}|${it.message}`,
		normalize,
		fetch: async ({ signal }, params: StreamParams) => {
			const token = await getToken();
			const { rows } = await chRead(
				baseUrl,
				token,
				'logs',
				logsRequest(params),
				RecentLogsResponseSchema,
				signal,
			);
			return rows.sort(
				(a, b) =>
					new Date(b.timestamp.replace(' ', 'T') + 'Z').getTime() -
					new Date(a.timestamp.replace(' ', 'T') + 'Z').getTime(),
			);
		},
		fetchMeta: async ({ signal }, params: StreamParams) => {
			const token = await getToken();
			const req: LogStatsRequest = { minutes: num(params['minutes']) };
			return chRead(baseUrl, token, 'stats', req, LogStatsResponseSchema, signal);
		},
	});
}
