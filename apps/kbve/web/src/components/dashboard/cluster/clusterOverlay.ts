import type {
	ClusterAlert,
	ClusterApp,
	ClusterOverview,
	ClusterWorkloadUsage,
} from '@kbve/proto/platform-schema';
import type { LogStat } from '@kbve/proto/clickhouse-schema';
import { detectAppStall, type ArgoApplication } from '../argoService';
import { GRAFANA_NAMESPACE_DASHBOARD } from '../argoView';

export type AppMark = 'degraded' | 'outofsync' | 'progressing' | 'synced';

const BAD_HEALTH = new Set(['Degraded', 'Missing']);

/** One app's mark on the rim: health outranks sync, which outranks a rollout in progress. */
export function appMark(a: ClusterApp): AppMark {
	if (BAD_HEALTH.has(a.health)) return 'degraded';
	if (a.sync === 'OutOfSync') return 'outofsync';
	if (a.health === 'Progressing') return 'progressing';
	return 'synced';
}

const ORDER: AppMark[] = ['degraded', 'outofsync', 'progressing', 'synced'];

/** The worst mark among a namespace's apps; null when no app deploys into it. */
export function worstApp(
	apps: readonly ClusterApp[] | undefined,
): AppMark | null {
	if (!apps?.length) return null;
	return apps
		.map(appMark)
		.reduce((w, m) => (ORDER.indexOf(m) < ORDER.indexOf(w) ? m : w));
}

const iso = (s: number) =>
	s > 0 ? new Date(s * 1000).toISOString() : undefined;

/** `detectAppStall` over the overview's app, which carries the fields it reads. */
export function appStall(a: ClusterApp) {
	const app = {
		metadata: { name: a.name, namespace: '', creationTimestamp: '' },
		spec: { project: '', destination: { server: '', namespace: '' } },
		status: {
			sync: { status: a.sync, revision: a.revision },
			health: { status: a.health },
			operationState: a.operation
				? { phase: a.operation, startedAt: iso(a.operation_started_at) }
				: undefined,
			reconciledAt: iso(a.reconciled_at),
		},
	} as unknown as ArgoApplication;
	return detectAppStall(app);
}

const SEVERITY = ['critical', 'error', 'warning', 'info'];

/** The worse of two severities, as alert labels word them. */
export function worse(a: string, b: string): string {
	const r = (s: string) => {
		const i = SEVERITY.indexOf(s.toLowerCase());
		return i < 0 ? SEVERITY.length : i;
	};
	return r(a) <= r(b) ? a : b;
}

/** Kubernetes' generated-name alphabet: no vowels, so a word in another workload's name cannot pass for a hash. */
const H = '[bcdfghjklmnpqrstvwxz2456789]';

/** What a controller appends to its workload's name to name a pod, as dashboard-proxy's `pod_pattern`. */
const POD_SUFFIX: Record<string, RegExp> = {
	Deployment: new RegExp(`^${H}{1,10}-${H}{5}$`),
	StatefulSet: /^[0-9]+$/,
	CronJob: new RegExp(`^[0-9]+-${H}{5}$`),
	DaemonSet: new RegExp(`^${H}{5}$`),
	Job: new RegExp(`^${H}{5}$`),
};

/** Whether `pod` is a name the workload's own controller would give it. */
export function podOf(
	pod: string,
	w: Pick<ClusterWorkloadUsage, 'kind' | 'name'>,
): boolean {
	if (w.kind === 'Pod') return pod === w.name;
	const suffix = POD_SUFFIX[w.kind];
	if (!suffix || !pod.startsWith(`${w.name}-`)) return false;
	return suffix.test(pod.slice(w.name.length + 1));
}

/** The alerts a workload owns: named by kind and name, or by a pod its controller made. */
export function workloadAlerts(
	alerts: readonly ClusterAlert[] | undefined,
	w: Pick<ClusterWorkloadUsage, 'kind' | 'name'>,
): ClusterAlert[] {
	return (alerts ?? []).filter((a) =>
		a.workload
			? a.workload_kind === w.kind && a.workload === w.name
			: !!a.pod && podOf(a.pod, w),
	);
}

/** Alerts firing across the cluster; null when they could not be read. */
export function firingCount(
	o: Pick<ClusterOverview, 'alerts' | 'alerts_error' | 'namespaces'> | null,
): number | null {
	if (!o || o.alerts_error) return null;
	return (o.namespaces ?? []).reduce(
		(t, n) => t + (n.alerts?.length ?? 0),
		o.alerts?.length ?? 0,
	);
}

export interface ErrorShare {
	errors: number;
	lines: number;
	share: number;
}

const ERROR_LEVELS = new Set(['error', 'fatal', 'critical', 'panic']);

/** Each namespace's share of log lines at error level or worse. */
export function errorShares(rows: readonly LogStat[]): Map<string, ErrorShare> {
	const m = new Map<string, ErrorShare>();
	for (const r of rows) {
		if (!r.pod_namespace) continue;
		const e = m.get(r.pod_namespace) ?? { errors: 0, lines: 0, share: 0 };
		e.lines += r.cnt;
		if (ERROR_LEVELS.has(r.level.toLowerCase())) e.errors += r.cnt;
		m.set(r.pod_namespace, e);
	}
	for (const e of m.values()) e.share = e.lines ? e.errors / e.lines : 0;
	return m;
}

export const ARGO_UI = 'https://argo.kbve.com';

export const argoAppUrl = (app: string) =>
	`${ARGO_UI}/applications/argocd/${encodeURIComponent(app)}`;

/** kube-prometheus-stack's "Compute Resources / Workload", uid from its file name like the namespace one. */
export const GRAFANA_WORKLOAD_DASHBOARD =
	'https://grafana.kbve.com/d/a164a7f0339f99e89cea5cb47e9be617';

export function grafanaUrl(
	ns: string,
	workload?: Pick<ClusterWorkloadUsage, 'kind' | 'name'>,
	range = '1h',
): string {
	const p = new URLSearchParams({ 'var-namespace': ns });
	let base = GRAFANA_NAMESPACE_DASHBOARD;
	if (workload) {
		base = GRAFANA_WORKLOAD_DASHBOARD;
		p.set('var-type', workload.kind.toLowerCase());
		p.set('var-workload', workload.name);
	}
	p.set('from', `now-${range}`);
	p.set('to', 'now');
	return `${base}?${p}`;
}

export function logsUrl(ns: string, pod?: string, range = '1h'): string {
	const p = new URLSearchParams({ range, ns });
	if (pod) p.set('pod', pod);
	return `/dashboard/clickhouse/?${p}`;
}

const SUPERADMIN = 0x40000000;
const DASHBOARD_MANAGE = 0x00000200;

export const canManage = (perms: number) =>
	(perms & (DASHBOARD_MANAGE | SUPERADMIN)) !== 0;
