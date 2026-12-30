import { atom, type ReadableAtom } from 'nanostores';
import {
	AlertEventsResponseSchema,
	AlertNamesResponseSchema,
	AlertSeverityResponseSchema,
	FiringAlertsResponseSchema,
	type AlertEvent,
	type AlertNameCount,
	type AlertSeverityCount,
	type FiringAlert,
} from '@kbve/proto/clickhouse-schema';
import { ReadError, postRead } from './clickhouse';
import type { DashGet } from './client';
import { clickhouseTime } from './errors';
import { dropPolledCopies } from './polledAlerts';
import { failureStatus, type ServiceStatus } from './status';

export type { AlertEvent, AlertNameCount, AlertSeverityCount, FiringAlert };

export type FetchStatus = 'idle' | 'loading' | 'ok' | 'error';

export type AlertsRange = '15m' | '1h' | '6h' | '24h' | '7d';

export interface AlertsRangeConfig {
	minutes: number;
	label: string;
}

export const ALERTS_RANGES: Record<AlertsRange, AlertsRangeConfig> = {
	'15m': { minutes: 15, label: '15m' },
	'1h': { minutes: 60, label: '1h' },
	'6h': { minutes: 360, label: '6h' },
	'24h': { minutes: 1440, label: '24h' },
	'7d': { minutes: 10080, label: '7d' },
};

export const ALERTS_RANGE_KEYS = Object.keys(ALERTS_RANGES) as AlertsRange[];

export const ALERTS_POLL_MS = 30_000;

// Under the poll, or every other poll answers from here.
const CACHE_TTL_MS = 20_000;

// The AlertFeedStopped rule in kube/vector allows the same silence.
const FEED_SILENCE_MS = 15 * 60_000;

/** Watchdog always fires and is sent again every 5 minutes, so silence is a dead feed, not all clear. */
export class FeedStoppedError extends Error {
	constructor() {
		super('The alert feed has stopped');
		this.name = 'FeedStoppedError';
	}
}

// kube-prometheus's own signals, routed to nobody: Watchdog always fires.
const PLUMBING = new Set(['Watchdog', 'InfoInhibitor']);

export function currentAlerts(rows: FiringAlert[]): FiringAlert[] {
	return dropPolledCopies(rows).filter((a) => !PLUMBING.has(a.alertname));
}

/** What fires now, seen over the last `minutes`; a feed gone silent throws. */
export async function fetchFiringAlerts(
	get: DashGet,
	minutes: number,
	signal?: AbortSignal,
	now: () => number = Date.now,
): Promise<FiringAlert[]> {
	const { rows } = await postRead(
		get,
		'alerts/firing',
		{ minutes },
		FiringAlertsResponseSchema,
		signal,
	);
	const oldest = now() - FEED_SILENCE_MS;
	if (!rows.some((a) => clickhouseTime(a.timestamp) >= oldest))
		throw new FeedStoppedError();
	return currentAlerts(rows);
}

/** An alert that asks for someone degrades the card; info and none do not. */
export function alertsStatus(firing: FiringAlert[]): ServiceStatus {
	return firing.every((a) => /^(info|none)$/i.test(a.severity)) ? 'ok' : 'degraded';
}

export type SeverityTone = 'bad' | 'warn' | 'info' | 'other';

export function severityTone(severity: string): SeverityTone {
	switch (severity.toLowerCase()) {
		case 'critical':
			return 'bad';
		case 'warning':
			return 'warn';
		case 'info':
			return 'info';
		default:
			return 'other';
	}
}

/** Why a read has nothing to show: the HTTP status, or null when no answer came or the feed is dead. */
export interface AlertsFailure {
	http: number | null;
}

/** One of the four reads. `$data` is null until it answers and again once it fails. */
export interface AlertsPanel<T> {
	$data: ReadableAtom<T[] | null>;
	$status: ReadableAtom<FetchStatus>;
	$failure: ReadableAtom<AlertsFailure | null>;
	fetch: (range: AlertsRange) => Promise<void>;
}

export interface AlertsStore {
	$range: ReturnType<typeof atom<AlertsRange>>;
	firing: AlertsPanel<FiringAlert>;
	recent: AlertsPanel<AlertEvent>;
	severity: AlertsPanel<AlertSeverityCount>;
	top: AlertsPanel<AlertNameCount>;
	fetchAll: (range: AlertsRange) => Promise<void>;
	/** Asks again for the range shown, past the cache. */
	refresh: () => Promise<void>;
}

/** The alerts as one client sees them; each provider holds its own. */
export function createAlertsStore(get: DashGet): AlertsStore {
	const $range = atom<AlertsRange>('1h');
	const caches: Map<AlertsRange, unknown>[] = [];

	function panel<T>(route: string, load: (minutes: number) => Promise<T[]>): AlertsPanel<T> {
		const $data = atom<T[] | null>(null);
		const $status = atom<FetchStatus>('idle');
		const $failure = atom<AlertsFailure | null>(null);
		const cache = new Map<AlertsRange, { at: number; rows: T[] }>();
		caches.push(cache);

		const show = (rows: T[]) => {
			$data.set(rows);
			$failure.set(null);
			$status.set('ok');
		};

		const fetch = async (range: AlertsRange) => {
			const kept = cache.get(range);
			if (kept && Date.now() - kept.at <= CACHE_TTL_MS) return show(kept.rows);
			$status.set('loading');
			try {
				const rows = await load(ALERTS_RANGES[range].minutes);
				if ($range.get() !== range) return;
				cache.set(range, { at: Date.now(), rows });
				show(rows);
			} catch (e) {
				const http = e instanceof ReadError ? e.status : null;
				// No session is a visitor who is not signed in, not a fault.
				if (http !== 401) console.warn(`[alerts] ${route} failed:`, e);
				if ($range.get() !== range) return;
				$data.set(null);
				$failure.set({ http });
				$status.set('error');
			}
		};
		return { $data, $status, $failure, fetch };
	}

	// Watchdog is in every window, so an empty answer is a dead feed here too.
	const some = <T>({ rows }: { rows: T[] }): T[] => {
		if (rows.length === 0) throw new FeedStoppedError();
		return rows;
	};

	const firing = panel('alerts/firing', (minutes) => fetchFiringAlerts(get, minutes));
	const recent = panel('alerts/recent', async (minutes) =>
		some(await postRead(get, 'alerts/recent', { minutes, limit: 100 }, AlertEventsResponseSchema)),
	);
	const severity = panel('alerts/severity', async (minutes) =>
		some(await postRead(get, 'alerts/severity', { minutes }, AlertSeverityResponseSchema)),
	);
	const top = panel('alerts/top', async (minutes) =>
		some(await postRead(get, 'alerts/top', { minutes, limit: 20 }, AlertNamesResponseSchema)),
	);

	const fetchAll = async (range: AlertsRange) => {
		await Promise.all([firing, recent, severity, top].map((p) => p.fetch(range)));
	};
	const refresh = () => {
		for (const c of caches) c.clear();
		return fetchAll($range.get());
	};
	return { $range, firing, recent, severity, top, fetchAll, refresh };
}

/** The status a card shows for the firing alerts; 'denied' is a refused account. */
export function alertsCardStatus(
	firing: FiringAlert[] | null,
	failure: AlertsFailure | null,
	online: boolean,
): ServiceStatus | 'denied' {
	if (firing) return alertsStatus(firing);
	if (!failure) return 'loading';
	if (failure.http === 401 || failure.http === 403) return 'denied';
	return failureStatus(failure.http, online);
}

export function formatRelative(ts: string): string {
	const t = clickhouseTime(ts);
	if (!Number.isFinite(t)) return ts;
	const m = Math.floor((Date.now() - t) / 60_000);
	if (m < 1) return 'just now';
	if (m < 60) return `${m}m ago`;
	const h = Math.floor(m / 60);
	if (h < 24) return `${h}h ago`;
	return `${Math.floor(h / 24)}d ago`;
}
