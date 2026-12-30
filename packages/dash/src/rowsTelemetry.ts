import { atom, type ReadableAtom } from 'nanostores';
import type { z } from 'zod';
import {
	RowsEndpointsResponseSchema,
	RowsErrorsResponseSchema,
	RowsRequestRateResponseSchema,
	RowsStatusResponseSchema,
	type RowsEndpoint,
	type RowsError,
	type RowsRequestRate,
	type RowsStatusCount,
} from '@kbve/proto/clickhouse-schema';
import type { FetchStatus } from './alerts';
import { ReadError, postRead } from './clickhouse';
import type { DashGet } from './client';
import { clickhouseTime } from './errors';
import { failureStatus, type ServiceStatus } from './status';

export type { RowsEndpoint, RowsError, RowsRequestRate, RowsStatusCount };

export type RowsRange = '15m' | '1h' | '6h' | '24h';

export interface RowsRangeConfig {
	minutes: number;
	bucket_seconds: number;
	label: string;
}

export const ROWS_RANGES: Record<RowsRange, RowsRangeConfig> = {
	'15m': { minutes: 15, bucket_seconds: 15, label: '15m' },
	'1h': { minutes: 60, bucket_seconds: 60, label: '1h' },
	'6h': { minutes: 360, bucket_seconds: 300, label: '6h' },
	'24h': { minutes: 1440, bucket_seconds: 900, label: '24h' },
};

export const ROWS_RANGE_KEYS = Object.keys(ROWS_RANGES) as RowsRange[];

export const ROWS_POLL_MS = 30_000;

// Under the poll, or every other poll answers from here.
const CACHE_TTL_MS = 20_000;

/** Why the last read failed: the HTTP status, or null when no answer came. */
export interface RowsFailure {
	http: number | null;
}

/** One of the four reads. A failed poll keeps `$data` for its range and sets `$failure`. */
export interface RowsPanel<T> {
	$data: ReadableAtom<T[] | null>;
	$status: ReadableAtom<FetchStatus>;
	$failure: ReadableAtom<RowsFailure | null>;
}

export interface RowsTelemetryStore {
	$range: ReturnType<typeof atom<RowsRange>>;
	requests: RowsPanel<RowsRequestRate>;
	statuses: RowsPanel<RowsStatusCount>;
	endpoints: RowsPanel<RowsEndpoint>;
	errors: RowsPanel<RowsError>;
	fetchAll: (range: RowsRange) => Promise<void>;
	/** Asks again for the range shown, past the cache. */
	refresh: () => Promise<void>;
}

/** The game API's traced requests as one client sees them; each provider holds its own. */
export function createRowsTelemetryStore(get: DashGet): RowsTelemetryStore {
	const $range = atom<RowsRange>('1h');
	const caches: Map<RowsRange, unknown>[] = [];
	const fetches: ((range: RowsRange) => Promise<void>)[] = [];

	function panel<T>(
		route: string,
		body: (range: RowsRangeConfig) => object,
		schema: z.ZodType<{ rows: T[] }>,
	): RowsPanel<T> {
		const $data = atom<T[] | null>(null);
		const $status = atom<FetchStatus>('idle');
		const $failure = atom<RowsFailure | null>(null);
		const cache = new Map<RowsRange, { at: number; rows: T[] }>();
		caches.push(cache);

		// Figures from another range must not stand under the new range's label.
		$range.listen(() => {
			$data.set(null);
			$failure.set(null);
			$status.set('loading');
		});

		const show = (rows: T[]) => {
			$data.set(rows);
			$failure.set(null);
			$status.set('ok');
		};

		fetches.push(async (range) => {
			const kept = cache.get(range);
			if (kept && Date.now() - kept.at <= CACHE_TTL_MS) return show(kept.rows);
			$status.set('loading');
			try {
				const { rows } = await postRead(get, route, body(ROWS_RANGES[range]), schema);
				if ($range.get() !== range) return;
				cache.set(range, { at: Date.now(), rows });
				show(rows);
			} catch (e) {
				const http = e instanceof ReadError ? e.status : null;
				// No session is a visitor who is not signed in, not a fault.
				if (http !== 401) console.warn(`[rows-telemetry] ${route} failed:`, e);
				if ($range.get() !== range) return;
				$failure.set({ http });
				$status.set('error');
			}
		});
		return { $data, $status, $failure };
	}

	const requests = panel(
		'rows/requests',
		({ minutes, bucket_seconds }) => ({ minutes, bucket_seconds }),
		RowsRequestRateResponseSchema,
	);
	const statuses = panel('rows/status', ({ minutes }) => ({ minutes }), RowsStatusResponseSchema);
	const endpoints = panel('rows/endpoints', ({ minutes }) => ({ minutes, limit: 20 }), RowsEndpointsResponseSchema);
	const errors = panel('rows/errors', ({ minutes }) => ({ minutes, limit: 50 }), RowsErrorsResponseSchema);

	const fetchAll = async (range: RowsRange) => {
		await Promise.all(fetches.map((fetch) => fetch(range)));
	};
	const refresh = () => {
		for (const c of caches) c.clear();
		return fetchAll($range.get());
	};
	return { $range, requests, statuses, endpoints, errors, fetchAll, refresh };
}

/** The status a card shows; 'denied' is a refused account. A window without one
 *  traced request vouches for nothing, so it is not an all-clear. */
export function rowsCardStatus(
	requests: RowsRequestRate[] | null,
	failure: RowsFailure | null,
	online: boolean,
): ServiceStatus | 'denied' {
	if (failure?.http === 401 || failure?.http === 403) return 'denied';
	if (failure) return failureStatus(failure.http, online);
	if (!requests) return 'loading';
	return requests.length ? 'ok' : 'unavailable';
}

export type HttpTone = 'bad' | 'warn' | 'info' | 'ok' | 'other';

export function httpTone(status: number): HttpTone {
	if (status >= 500) return 'bad';
	if (status >= 400) return 'warn';
	if (status >= 300) return 'info';
	if (status >= 200) return 'ok';
	return 'other';
}

export function formatBucketTick(at: string): string {
	return new Date(clickhouseTime(at)).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}
