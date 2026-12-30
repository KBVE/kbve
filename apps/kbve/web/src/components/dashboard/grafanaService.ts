import { atom } from 'nanostores';
import { initSupa, getSupa } from '@/lib/supa';
import { sessionToken } from './sessionFetch';
import { cacheGet, cacheSet } from '@/lib/idb-cache';

export type DashboardState =
	| 'loading'
	| 'authenticated'
	| 'unauthenticated'
	| 'forbidden';

export type TimeRangeKey = '1h' | '6h' | '24h' | '7d';

export interface TimeRangeConfig {
	label: string;
	seconds: number;
	step: number;
	restartWindow: string;
}

export interface MetricSnapshot {
	cpu: number | null;
	memory: number | null;
	disk: number | null;
	networkRx: number | null;
	networkTx: number | null;
	pvcUsage: number | null;
	pods: number | null;
	nodes: number | null;
	containers: number | null;
	podRestarts: number | null;
	failedPods: number | null;
	pendingPods: number | null;
	deployments: number | null;
}

export interface TimeSeriesPoint {
	timestamp: number;
	cpu: number | null;
	memory: number | null;
}

export interface K8sTimeSeriesPoint {
	timestamp: number;
	pods: number | null;
}

export interface NetworkTimeSeriesPoint {
	timestamp: number;
	rx: number | null;
	tx: number | null;
}

export interface DiskTimeSeriesPoint {
	timestamp: number;
	disk: number | null;
}

export interface TrendInfo {
	direction: 'up' | 'down' | 'flat';
	percentChange: number | null;
}

export interface SparklinePoint {
	t: number;
	v: number;
}

/** The span a range query asked for, in epoch seconds, and its spacing. */
export interface QueryWindow {
	start: number;
	end: number;
	step: number;
}

interface CachedDashboard {
	window?: QueryWindow;
	snapshot: MetricSnapshot;
	timeSeries: TimeSeriesPoint[];
	k8sTimeSeries: K8sTimeSeriesPoint[];
	networkTimeSeries: NetworkTimeSeriesPoint[];
	diskTimeSeries: DiskTimeSeriesPoint[];
	trends: Record<string, TrendInfo>;
	sparklines: Record<string, SparklinePoint[]>;
	timeRange: TimeRangeKey;
	cached_at: number;
	user_id: string;
}

const CACHE_KEY_PREFIX = 'cache:grafana:cluster';
// Keyed by uid: numeric ids are renumbered whenever Grafana's database is
// rebuilt, and a stale cached id 404s every query.
const DS_CACHE_KEY = 'cache:grafana:ds-uid';
const TR_STORAGE_KEY = 'grafana:timeRange';
const CACHE_TTL_MS = 5 * 60 * 1000;
const PROXY_BASE = '/dashboard/grafana/proxy';
const FETCH_TIMEOUT_MS = 15_000;

const inflight = new Map<string, Promise<unknown>>();

function dedupedQuery<T>(key: string, run: () => Promise<T>): Promise<T> {
	const existing = inflight.get(key) as Promise<T> | undefined;
	if (existing) return existing;
	const p = run().finally(() => inflight.delete(key));
	inflight.set(key, p);
	return p;
}

async function fetchWithTimeout(
	url: string,
	init: RequestInit = {},
	ms: number = FETCH_TIMEOUT_MS,
): Promise<Response> {
	const controller = new AbortController();
	const handle = setTimeout(() => controller.abort(), ms);
	try {
		return await fetch(url, { ...init, signal: controller.signal });
	} finally {
		clearTimeout(handle);
	}
}

export const TIME_RANGES: Record<TimeRangeKey, TimeRangeConfig> = {
	'1h': { label: '1h', seconds: 3600, step: 60, restartWindow: '1h' },
	'6h': { label: '6h', seconds: 21600, step: 300, restartWindow: '6h' },
	'24h': { label: '24h', seconds: 86400, step: 900, restartWindow: '24h' },
	'7d': { label: '7d', seconds: 604800, step: 3600, restartWindow: '7d' },
};

export const TIME_RANGE_KEYS = Object.keys(TIME_RANGES) as TimeRangeKey[];

const QUERIES = {
	cpu: 'avg(100 - (avg by (instance) (irate(node_cpu_seconds_total{mode="idle"}[5m])) * 100))',
	memory: '(1 - (sum(node_memory_MemAvailable_bytes) / sum(node_memory_MemTotal_bytes))) * 100',
	disk: '(1 - (sum(node_filesystem_avail_bytes{mountpoint="/",fstype!="rootfs"}) / sum(node_filesystem_size_bytes{mountpoint="/",fstype!="rootfs"}))) * 100',
	networkRx:
		'sum(rate(node_network_receive_bytes_total{device!~"lo|veth.*|docker.*|flannel.*|cali.*|cbr.*"}[5m]))',
	networkTx:
		'sum(rate(node_network_transmit_bytes_total{device!~"lo|veth.*|docker.*|flannel.*|cali.*|cbr.*"}[5m]))',
	pvcUsage:
		'sum(kubelet_volume_stats_used_bytes) / sum(kubelet_volume_stats_capacity_bytes) * 100',
	pods: 'sum(kube_pod_status_phase{phase="Running"})',
	nodes: 'count(kube_node_info)',
	containers: 'sum(kube_pod_container_status_running)',
	failedPods: 'sum(kube_pod_status_phase{phase="Failed"})',
	pendingPods: 'sum(kube_pod_status_phase{phase="Pending"})',
	deployments: 'count(kube_deployment_created)',
} as const;

function podRestartsQuery(window: string): string {
	return `sum(increase(kube_pod_container_status_restarts_total[${window}]))`;
}

export const EMPTY_SNAPSHOT: MetricSnapshot = {
	cpu: null,
	memory: null,
	disk: null,
	networkRx: null,
	networkTx: null,
	pvcUsage: null,
	pods: null,
	nodes: null,
	containers: null,
	podRestarts: null,
	failedPods: null,
	pendingPods: null,
	deployments: null,
};

export const RESOURCE_THRESHOLDS = { warn: 70, crit: 85 };

class AccessRestrictedError extends Error {
	constructor() {
		super('Access restricted');
		this.name = 'AccessRestrictedError';
	}
}

export function formatBytes(bytesPerSec: number | null): string {
	if (bytesPerSec == null) return '--';
	if (bytesPerSec >= 1_000_000_000)
		return `${(bytesPerSec / 1_000_000_000).toFixed(1)} GB/s`;
	if (bytesPerSec >= 1_000_000)
		return `${(bytesPerSec / 1_000_000).toFixed(1)} MB/s`;
	if (bytesPerSec >= 1_000) return `${(bytesPerSec / 1_000).toFixed(1)} KB/s`;
	return `${bytesPerSec.toFixed(0)} B/s`;
}

export function getThresholdColor(
	value: number,
	thresholds: { warn: number; crit: number },
): string {
	if (value >= thresholds.crit) return '#ef4444';
	if (value >= thresholds.warn) return '#eab308';
	return '#22c55e';
}

function computeTrend(
	current: number | null,
	previous: number | null,
): TrendInfo {
	if (current == null || previous == null || previous === 0) {
		return { direction: 'flat', percentChange: null };
	}
	const change = ((current - previous) / Math.abs(previous)) * 100;
	return {
		direction: change > 0.5 ? 'up' : change < -0.5 ? 'down' : 'flat',
		percentChange: change,
	};
}

function computeSparkline(
	rangeData: Array<[number, string]>,
	targetPoints = 12,
): SparklinePoint[] {
	if (rangeData.length === 0) return [];
	if (rangeData.length <= targetPoints) {
		return rangeData.map(([t, v]) => ({ t, v: parseFloat(v) }));
	}
	const step = Math.floor(rangeData.length / targetPoints);
	const result: SparklinePoint[] = [];
	for (let i = 0; i < rangeData.length; i += step) {
		const [t, v] = rangeData[i];
		result.push({ t, v: parseFloat(v) });
	}
	return result;
}

function cacheKey(tr: TimeRangeKey): string {
	return `${CACHE_KEY_PREFIX}:${tr}`;
}

function getCachedDashboard(
	userId: string,
	tr: TimeRangeKey,
): CachedDashboard | null {
	try {
		const raw = localStorage.getItem(cacheKey(tr));
		if (!raw) return null;
		const cached: CachedDashboard = JSON.parse(raw);
		if (cached.user_id !== userId) {
			localStorage.removeItem(cacheKey(tr));
			return null;
		}
		if (Date.now() - cached.cached_at > CACHE_TTL_MS) return null;
		return cached;
	} catch {
		return null;
	}
}

function setCachedDashboard(data: CachedDashboard): void {
	try {
		localStorage.setItem(cacheKey(data.timeRange), JSON.stringify(data));
	} catch {
		/* quota */
	}
}

function forgetDatasourceOn404(resp: Response): void {
	if (resp.status !== 404) return;
	try {
		localStorage.removeItem(DS_CACHE_KEY);
	} catch {
		/* ignore */
	}
}

async function findPrometheusDatasourceId(
	token: string,
): Promise<string | null> {
	try {
		const cached = localStorage.getItem(DS_CACHE_KEY);
		if (cached) return cached;
	} catch {
		/* ignore */
	}

	return dedupedQuery('ds:list', async () => {
		try {
			const resp = await fetchWithTimeout(
				`${PROXY_BASE}/api/datasources`,
				{
					headers: { Authorization: `Bearer ${token}` },
				},
			);
			if (resp.status === 403) throw new AccessRestrictedError();
			if (!resp.ok) return null;
			const sources: Array<{ uid: string; type: string; name: string }> =
				await resp.json();
			const prom = sources.find(
				(s) => s.type === 'prometheus' || s.name === 'Prometheus',
			);
			if (!prom) return null;
			try {
				localStorage.setItem(DS_CACHE_KEY, prom.uid);
			} catch {
				/* ignore */
			}
			return prom.uid;
		} catch (e) {
			if (e instanceof AccessRestrictedError) throw e;
			return null;
		}
	});
}

async function promQuery<R>(
	token: string,
	dsId: string,
	path: 'query' | 'query_range',
	params: Record<string, string | number>,
): Promise<R[]> {
	const body = new URLSearchParams(
		Object.entries(params).map(([k, v]) => [k, String(v)]),
	);
	return dedupedQuery(`${path}:${dsId}:${body}`, async () => {
		const resp = await fetchWithTimeout(
			`${PROXY_BASE}/api/datasources/proxy/uid/${dsId}/api/v1/${path}`,
			{
				method: 'POST',
				headers: {
					Authorization: `Bearer ${token}`,
					'Content-Type': 'application/x-www-form-urlencoded',
				},
				body: body.toString(),
			},
		);
		forgetDatasourceOn404(resp);
		if (resp.status === 403) throw new AccessRestrictedError();
		if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
		const data = await resp.json();
		return (data?.data?.result ?? []) as R[];
	});
}

async function queryInstant(
	token: string,
	dsId: string,
	expr: string,
	time?: number,
): Promise<number | null> {
	const rows = await promQuery<{ value?: [number, string] }>(
		token,
		dsId,
		'query',
		time == null ? { query: expr } : { query: expr, time },
	);
	const val = rows[0]?.value?.[1];
	return val != null ? parseFloat(val) : null;
}

async function queryRange(
	token: string,
	dsId: string,
	expr: string,
	start: number,
	end: number,
	step: number,
): Promise<Array<[number, string]>> {
	const rows = await promQuery<{ values?: Array<[number, string]> }>(
		token,
		dsId,
		'query_range',
		{ query: expr, start, end, step },
	);
	return rows[0]?.values ?? [];
}

/** One figure from the cluster's Prometheus, for pages that need only that. */
export async function promInstant(
	token: string,
	expr: string,
): Promise<number | null> {
	const dsId = await findPrometheusDatasourceId(token);
	if (dsId == null)
		throw new Error('Could not find Prometheus datasource in Grafana');
	return queryInstant(token, dsId, expr);
}

/** Every series an expression answers with. */
export async function promVector(
	token: string,
	expr: string,
): Promise<{ metric: Record<string, string>; value: number }[]> {
	const dsId = await findPrometheusDatasourceId(token);
	if (dsId == null)
		throw new Error('Could not find Prometheus datasource in Grafana');
	const rows = await promQuery<{
		metric: Record<string, string>;
		value?: [number, string];
	}>(token, dsId, 'query', { query: expr });
	return rows.map((r) => ({
		metric: r.metric,
		value: parseFloat(r.value?.[1] ?? 'NaN'),
	}));
}

class GrafanaService {
	public readonly $state = atom<DashboardState>('loading');
	public readonly $accessToken = atom<string | null>(null);
	public readonly $userId = atom<string | null>(null);

	public readonly $snapshot = atom<MetricSnapshot>(EMPTY_SNAPSHOT);
	public readonly $window = atom<QueryWindow | null>(null);
	public readonly $timeSeries = atom<TimeSeriesPoint[]>([]);
	public readonly $k8sTimeSeries = atom<K8sTimeSeriesPoint[]>([]);
	public readonly $networkTimeSeries = atom<NetworkTimeSeriesPoint[]>([]);
	public readonly $diskTimeSeries = atom<DiskTimeSeriesPoint[]>([]);
	public readonly $trends = atom<Record<string, TrendInfo>>({});
	public readonly $sparklines = atom<Record<string, SparklinePoint[]>>({});

	public readonly $fromCache = atom<boolean>(false);
	public readonly $refreshing = atom<boolean>(false);
	public readonly $error = atom<string | null>(null);
	public readonly $timeRange = atom<TimeRangeKey>(this._loadTimeRange());

	public readonly $alerts = atom<Alert[]>([]);
	public readonly $alertsFiring = atom<number>(0);
	public readonly $alertsPending = atom<number>(0);
	public readonly $alertsLoaded = atom<boolean>(false);
	public readonly $alertsError = atom<string | null>(null);

	private _loadTimeRange(): TimeRangeKey {
		try {
			const saved = localStorage.getItem(TR_STORAGE_KEY);
			if (saved && saved in TIME_RANGES) return saved as TimeRangeKey;
		} catch {
			/* ignore */
		}
		return '6h';
	}

	public async initAuth(): Promise<void> {
		try {
			await initSupa();
			const supa = getSupa();
			const sessionResult = await supa.getSession().catch(() => null);
			const session = sessionResult?.session ?? null;

			if (!session?.access_token) {
				this.$state.set('unauthenticated');
				return;
			}

			const token = session.access_token as string;
			const uid = String(session.user?.id ?? '');

			this.$accessToken.set(token);
			this.$userId.set(uid || null);
			this.$state.set('authenticated');

			if (uid) {
				this.fetchMetrics(token, uid, this.$timeRange.get());
			}
		} catch {
			this.$state.set('unauthenticated');
		}
	}

	private _seq = 0;

	/** The live session's token; the one read at load goes stale within the hour. */
	public async token(): Promise<string | null> {
		const token = await sessionToken();
		if (token) this.$accessToken.set(token);
		return token;
	}

	public async fetchMetrics(
		token: string,
		uid: string,
		tr: TimeRangeKey,
		skipCache = false,
	): Promise<void> {
		const seq = ++this._seq;
		const stale = () => seq !== this._seq;
		if (!skipCache) {
			const cached = getCachedDashboard(uid, tr);
			if (cached) {
				this.$snapshot.set(cached.snapshot);
				this.$window.set(cached.window ?? null);
				this.$timeSeries.set(cached.timeSeries);
				this.$k8sTimeSeries.set(cached.k8sTimeSeries ?? []);
				this.$networkTimeSeries.set(cached.networkTimeSeries ?? []);
				this.$diskTimeSeries.set(cached.diskTimeSeries ?? []);
				this.$trends.set(cached.trends ?? {});
				this.$sparklines.set(cached.sparklines ?? {});
				this.$fromCache.set(true);
				this.$refreshing.set(false);
				return;
			}
		}

		this.$refreshing.set(true);
		this.$error.set(null);

		const failures: string[] = [];
		const soft = <T>(p: Promise<T>, fallback: T): Promise<T> =>
			p.catch((e: unknown) => {
				if (e instanceof AccessRestrictedError) throw e;
				failures.push(
					e instanceof DOMException && e.name === 'AbortError'
						? 'timed out'
						: e instanceof Error
							? e.message
							: 'failed',
				);
				return fallback;
			});

		try {
			const dsId = await findPrometheusDatasourceId(token);
			if (stale()) return;
			if (dsId == null) {
				this.$error.set(
					'Could not find Prometheus datasource in Grafana',
				);
				return;
			}

			const config = TIME_RANGES[tr];
			const now = Math.floor(Date.now() / 1000);
			const rangeStart = now - config.seconds;

			const [
				cpu,
				memory,
				disk,
				networkRx,
				networkTx,
				pvcUsage,
				pods,
				nodes,
				containers,
				podRestarts,
				failedPods,
				pendingPods,
				deployments,
			] = await Promise.all([
				soft(queryInstant(token, dsId, QUERIES.cpu), null),
				soft(queryInstant(token, dsId, QUERIES.memory), null),
				soft(queryInstant(token, dsId, QUERIES.disk), null),
				soft(queryInstant(token, dsId, QUERIES.networkRx), null),
				soft(queryInstant(token, dsId, QUERIES.networkTx), null),
				soft(queryInstant(token, dsId, QUERIES.pvcUsage), null),
				soft(queryInstant(token, dsId, QUERIES.pods), null),
				soft(queryInstant(token, dsId, QUERIES.nodes), null),
				soft(queryInstant(token, dsId, QUERIES.containers), null),
				soft(queryInstant(
					token,
					dsId,
					podRestartsQuery(config.restartWindow),
				), null),
				soft(queryInstant(token, dsId, QUERIES.failedPods), null),
				soft(queryInstant(token, dsId, QUERIES.pendingPods), null),
				soft(queryInstant(token, dsId, QUERIES.deployments), null),
			]);

			if (stale()) return;
			const snap: MetricSnapshot = {
				cpu,
				memory,
				disk,
				networkRx,
				networkTx,
				pvcUsage,
				pods,
				nodes,
				containers,
				podRestarts:
					podRestarts != null ? Math.round(podRestarts) : null,
				failedPods,
				pendingPods,
				deployments,
			};
			this.$snapshot.set(snap);

			const [rangeResults, trendResults] = await Promise.all([
				Promise.all([
					soft(queryRange(
						token,
						dsId,
						QUERIES.cpu,
						rangeStart,
						now,
						config.step,
					), []),
					soft(queryRange(
						token,
						dsId,
						QUERIES.memory,
						rangeStart,
						now,
						config.step,
					), []),
					soft(queryRange(
						token,
						dsId,
						QUERIES.pods,
						rangeStart,
						now,
						config.step,
					), []),
					soft(queryRange(
						token,
						dsId,
						QUERIES.networkRx,
						rangeStart,
						now,
						config.step,
					), []),
					soft(queryRange(
						token,
						dsId,
						QUERIES.networkTx,
						rangeStart,
						now,
						config.step,
					), []),
					soft(queryRange(
						token,
						dsId,
						QUERIES.disk,
						rangeStart,
						now,
						config.step,
					), []),
				]),
				Promise.all([
					soft(queryInstant(token, dsId, QUERIES.cpu, rangeStart), null),
					soft(queryInstant(token, dsId, QUERIES.memory, rangeStart), null),
					soft(queryInstant(token, dsId, QUERIES.disk, rangeStart), null),
					soft(queryInstant(token, dsId, QUERIES.pods, rangeStart), null),
					soft(queryInstant(token, dsId, QUERIES.containers, rangeStart), null),
					soft(queryInstant(
						token,
						dsId,
						QUERIES.deployments,
						rangeStart,
					), null),
				]),
			]);

			if (stale()) return;
			const [cpuRange, memRange, podRange, rxRange, txRange, diskRange] =
				rangeResults;
			const [
				prevCpu,
				prevMem,
				prevDisk,
				prevPods,
				prevContainers,
				prevDeploys,
			] = trendResults;

			const tsMap = new Map<number, TimeSeriesPoint>();
			for (const [ts, val] of cpuRange) {
				tsMap.set(ts, {
					timestamp: ts,
					cpu: parseFloat(val),
					memory: null,
				});
			}
			for (const [ts, val] of memRange) {
				const existing = tsMap.get(ts);
				if (existing) {
					existing.memory = parseFloat(val);
				} else {
					tsMap.set(ts, {
						timestamp: ts,
						cpu: null,
						memory: parseFloat(val),
					});
				}
			}
			const ts = Array.from(tsMap.values()).sort(
				(a, b) => a.timestamp - b.timestamp,
			);
			const window = { start: rangeStart, end: now, step: config.step };
			this.$window.set(window);
			this.$timeSeries.set(ts);

			const k8sTs: K8sTimeSeriesPoint[] = podRange.map(([t, val]) => ({
				timestamp: t,
				pods: parseFloat(val),
			}));
			this.$k8sTimeSeries.set(k8sTs);

			const netMap = new Map<number, NetworkTimeSeriesPoint>();
			for (const [t, val] of rxRange) {
				netMap.set(t, { timestamp: t, rx: parseFloat(val), tx: null });
			}
			for (const [t, val] of txRange) {
				const existing = netMap.get(t);
				if (existing) {
					existing.tx = parseFloat(val);
				} else {
					netMap.set(t, {
						timestamp: t,
						rx: null,
						tx: parseFloat(val),
					});
				}
			}
			const netTs = Array.from(netMap.values()).sort(
				(a, b) => a.timestamp - b.timestamp,
			);
			this.$networkTimeSeries.set(netTs);

			const diskTs: DiskTimeSeriesPoint[] = diskRange.map(([t, val]) => ({
				timestamp: t,
				disk: parseFloat(val),
			}));
			this.$diskTimeSeries.set(diskTs);

			const newTrends: Record<string, TrendInfo> = {
				cpu: computeTrend(cpu, prevCpu),
				memory: computeTrend(memory, prevMem),
				disk: computeTrend(disk, prevDisk),
				pods: computeTrend(pods, prevPods),
				containers: computeTrend(containers, prevContainers),
				deployments: computeTrend(deployments, prevDeploys),
			};
			this.$trends.set(newTrends);

			const newSparklines: Record<string, SparklinePoint[]> = {
				cpu: computeSparkline(cpuRange),
				memory: computeSparkline(memRange),
				disk: computeSparkline(diskRange),
				pods: computeSparkline(podRange),
			};
			this.$sparklines.set(newSparklines);

			this.$fromCache.set(false);
			if (failures.length) {
				this.$error.set(
					`${failures.length} Prometheus ${failures.length === 1 ? 'query' : 'queries'} failed (${[...new Set(failures)].join(', ')})`,
				);
				return;
			}
			setCachedDashboard({
				window,
				snapshot: snap,
				timeSeries: ts,
				k8sTimeSeries: k8sTs,
				networkTimeSeries: netTs,
				diskTimeSeries: diskTs,
				trends: newTrends,
				sparklines: newSparklines,
				timeRange: tr,
				cached_at: Date.now(),
				user_id: uid,
			});
		} catch (e: unknown) {
			if (stale()) return;
			if (e instanceof AccessRestrictedError) {
				this.$state.set('forbidden');
				return;
			}
			this.$error.set(
				e instanceof Error ? e.message : 'Failed to fetch metrics',
			);
		} finally {
			if (!stale()) this.$refreshing.set(false);
		}
	}

	public setTimeRange(tr: TimeRangeKey): void {
		if (tr === this.$timeRange.get()) return;
		this.$timeRange.set(tr);
		try {
			localStorage.setItem(TR_STORAGE_KEY, tr);
		} catch {
			/* ignore */
		}
		// What is loading belongs to the range just left.
		this._seq++;
		this.$refreshing.set(false);
		void this._load();
	}

	public refresh(): void {
		if (!this.$refreshing.get()) void this._load();
	}

	private async _load(): Promise<void> {
		const uid = this.$userId.get();
		if (!uid) return;
		const token = await this.token();
		if (this.$userId.get() !== uid) return;
		if (!token) {
			this.$error.set('Could not read your session');
			return;
		}
		await this.fetchMetrics(token, uid, this.$timeRange.get(), true);
	}
}

export const grafanaService = new GrafanaService();

export interface Alert {
	labels: Record<string, string>;
	annotations: Record<string, string>;
	state: 'firing' | 'pending' | 'inactive' | string;
	activeAt: string | null;
	value: string | null;
}

export interface AlertsSnapshot {
	alerts: Alert[];
	firingCount: number;
	pendingCount: number;
	fetchedAt: number;
	fromCache: boolean;
}

interface CachedAlerts {
	snapshot: AlertsSnapshot;
	user_id: string;
}

// Alert state is "now", so the cache is keyed by user alone.
const ALERTS_CACHE_KEY = 'cache:grafana:alerts';
const ALERTS_CACHE_TTL_MS = 60 * 1000;

function getCachedAlerts(uid: string): AlertsSnapshot | null {
	try {
		const raw = localStorage.getItem(ALERTS_CACHE_KEY);
		if (!raw) return null;
		const cached: CachedAlerts = JSON.parse(raw);
		if (cached.user_id !== uid) {
			localStorage.removeItem(ALERTS_CACHE_KEY);
			return null;
		}
		if (Date.now() - cached.snapshot.fetchedAt > ALERTS_CACHE_TTL_MS) {
			return null;
		}
		return { ...cached.snapshot, fromCache: true };
	} catch {
		return null;
	}
}

function setCachedAlerts(uid: string, snapshot: AlertsSnapshot): void {
	try {
		const payload: CachedAlerts = {
			snapshot: { ...snapshot, fromCache: false },
			user_id: uid,
		};
		localStorage.setItem(ALERTS_CACHE_KEY, JSON.stringify(payload));
	} catch {
		/* quota exceeded */
	}
}

function rankAlert(a: Alert): number {
	const sev = (a.labels.severity ?? '').toLowerCase();
	if (sev === 'critical') return 0;
	if (sev === 'high') return 1;
	if (sev === 'warning' || sev === 'medium') return 2;
	if (sev === 'info' || sev === 'low') return 3;
	return 4;
}

export async function fetchAlerts(
	token: string,
	uid: string,
	skipCache = false,
): Promise<AlertsSnapshot | null> {
	if (!skipCache) {
		const cached = getCachedAlerts(uid);
		if (cached) return cached;
	}

	const dsId = await findPrometheusDatasourceId(token);
	if (dsId == null) return null;

	const resp = await fetchWithTimeout(
		`${PROXY_BASE}/api/datasources/proxy/uid/${dsId}/api/v1/alerts`,
		{ headers: { Authorization: `Bearer ${token}` } },
	);

	forgetDatasourceOn404(resp);
	if (resp.status === 403) {
		throw new AccessRestrictedError();
	}
	if (!resp.ok) return null;

	const body: { data?: { alerts?: Alert[] } } = await resp.json();
	// Watchdog and InfoInhibitor always fire, and carry severity "none".
	const raw = (body?.data?.alerts ?? []).filter(
		(a) => a.labels.severity !== 'none',
	);

	const sorted = [...raw].sort((a, b) => {
		const sevDiff = rankAlert(a) - rankAlert(b);
		if (sevDiff !== 0) return sevDiff;
		return (a.labels.alertname ?? '').localeCompare(
			b.labels.alertname ?? '',
		);
	});

	const snapshot: AlertsSnapshot = {
		alerts: sorted,
		firingCount: sorted.filter((a) => a.state === 'firing').length,
		pendingCount: sorted.filter((a) => a.state === 'pending').length,
		fetchedAt: Date.now(),
		fromCache: false,
	};

	setCachedAlerts(uid, snapshot);
	return snapshot;
}
