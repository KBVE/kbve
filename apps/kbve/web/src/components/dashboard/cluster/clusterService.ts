import {
	ClusterNamespaceSchema,
	ClusterOverviewSchema,
	ClusterWorkloadSchema,
	type ClusterNamespace,
	type ClusterOverview,
	type ClusterWorkload,
} from '@kbve/proto/platform-schema';
import { post, sessionToken } from '../sessionFetch';
import { staffPermissions } from '../staffPermissions';
import {
	fetchClusterHealth,
	hardRefreshApplication,
	isAutoSynced,
	rollbackApplication,
	syncApplication,
	type ClusterHealth,
} from '../argoService';
import { fetchStats } from '../clickhouseService';
import { historyOf, type HistoryEntry } from '../argoView';
import { canManage, errorShares, type ErrorShare } from './clusterOverlay';

const BASE = '/dashboard/cluster/v1';

async function token(): Promise<string> {
	const t = await sessionToken();
	if (!t) throw new Error('Could not read your session');
	return t;
}

async function read<T>(
	route: string,
	body: object,
	parse: (v: unknown) => T,
): Promise<T> {
	return parse(await post<unknown>(`${BASE}/${route}`, await token(), body));
}

export const fetchOverview = (): Promise<ClusterOverview> =>
	read('overview', {}, (v) => ClusterOverviewSchema.parse(v));

export const fetchNamespace = (namespace: string): Promise<ClusterNamespace> =>
	read('namespace', { namespace }, (v) => ClusterNamespaceSchema.parse(v));

export const fetchWorkload = (
	namespace: string,
	kind: string,
	name: string,
	minutes = 60,
): Promise<ClusterWorkload> =>
	read('workload', { namespace, kind, name, minutes }, (v) =>
		ClusterWorkloadSchema.parse(v),
	);

/** Each namespace's share of error lines over the last hour, from ClickHouse. */
export const fetchErrorShares = async (): Promise<Map<string, ErrorShare>> =>
	errorShares(await fetchStats(await token(), 60, { hideHeartbeat: true }));

/** The cluster totals the Argo page shows, from the same queries. */
export const fetchTotals = async (): Promise<ClusterHealth | null> =>
	fetchClusterHealth(await token());

/** Whether the session may sync, refresh and roll back; the proxy checks again on each. */
export async function fetchCanManage(): Promise<boolean> {
	return canManage(await staffPermissions());
}

export interface AppHistory {
	/** Newest first. */
	entries: HistoryEntry[];
	autoSync: boolean;
}

/** An app's deployment history, and whether auto-sync rules out a rollback. */
export async function fetchAppHistory(app: string): Promise<AppHistory> {
	const resp = await fetch(
		`/dashboard/argo/proxy/api/v1/applications/${encodeURIComponent(app)}`,
		{
			headers: { Authorization: `Bearer ${await token()}` },
			signal: AbortSignal.timeout(15000),
		},
	);
	if (!resp.ok) throw new Error(`Argo CD: HTTP ${resp.status}`);
	const body = await resp.json();
	return { entries: historyOf(body), autoSync: isAutoSynced(body) };
}

export type AppAction =
	{ kind: 'sync' } | { kind: 'refresh' } | { kind: 'rollback'; id: number };

export async function runAppAction(app: string, a: AppAction): Promise<void> {
	const t = await token();
	if (a.kind === 'sync') return syncApplication(t, app);
	if (a.kind === 'refresh') return hardRefreshApplication(t, app);
	return rollbackApplication(t, app, a.id);
}

export type { ClusterHealth, ErrorShare };

export {
	formatBytes,
	formatCores,
	formatRate,
	health,
	type Health,
} from '@kbve/dash';
