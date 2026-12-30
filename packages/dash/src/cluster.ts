import {
	ClusterOverviewSchema,
	type ClusterNamespaceUsage,
	type ClusterNode,
	type ClusterOverview,
} from '@kbve/proto/platform-schema';
import type { DashGet } from './client';
import { loadTone, type ServiceStatus } from './status';

/** The overview's figures as kbve.com's Monitoring card shows them. */
export interface Monitor {
	/** A null count here is a missing source, not a zero. */
	nodes: number | null;
	/** Over the nodes read for it only; null when none was. */
	cpuPercent: number | null;
	cpuNodes: number;
	memoryPercent: number | null;
	memoryNodes: number;
	pods: number | null;
	namespaces: number | null;
	peers: number | null;
	hosts: NodeLoads[];
	status: ServiceStatus;
}

export interface NodeLoads {
	name: string;
	os: string;
	loads: Load[];
}

/** One bar; percent, and so tone, is absent when the node reported no reading. */
export interface Load {
	label: string;
	percent: number | null;
	text: string;
	tone?: 'ok' | 'warn' | 'bad';
}

export type { ClusterNamespaceUsage, ClusterNode, ClusterOverview };

export const CLUSTER_OVERVIEW = '/dashboard/cluster/v1/overview';

/** kbve.platform.v1.ClusterOverview, parsed by its generated schema. */
export async function fetchClusterOverview(
	get: DashGet,
): Promise<ClusterOverview | null> {
	try {
		const resp = await get(CLUSTER_OVERVIEW, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: '{}',
		});
		if (!resp.ok) return null;
		const parsed = ClusterOverviewSchema.safeParse(await resp.json());
		return parsed.success ? parsed.data : null;
	} catch {
		return null;
	}
}

export type Health = 'ok' | 'warn' | 'bad' | 'idle';

/** Every pod ready and none restarted in the hour is ok; some ready or restarts is warn; pods and none ready is bad. */
export function health(u: {
	pods?: number;
	ready_pods?: number;
	restarts?: number;
}): Health {
	const pods = u.pods ?? 0;
	const ready = u.ready_pods ?? 0;
	if (pods === 0) return 'idle';
	if (ready === 0) return 'bad';
	if (ready < pods || (u.restarts ?? 0) > 0) return 'warn';
	return 'ok';
}

/** Namespaces not fully healthy, worst first. */
export function troubled(
	namespaces: readonly ClusterNamespaceUsage[] | undefined,
): Array<ClusterNamespaceUsage & { health: 'warn' | 'bad' }> {
	const rank = { bad: 0, warn: 1 } as const;
	return (namespaces ?? [])
		.map((n) => ({ ...n, health: health(n) }))
		.filter(
			(n): n is ClusterNamespaceUsage & { health: 'warn' | 'bad' } =>
				n.health === 'warn' || n.health === 'bad',
		)
		.sort(
			(a, b) =>
				rank[a.health] - rank[b.health] ||
				(b.restarts ?? 0) - (a.restarts ?? 0),
		);
}

export function clusterStatus(o: ClusterOverview): ServiceStatus {
	if (!o.nodes?.length || !o.namespaces?.some((n) => n.pods > 0))
		return 'unavailable';
	const t = troubled(o.namespaces);
	if (t.some((n) => n.health === 'bad')) return 'error';
	if (t.length) return 'degraded';
	return o.restarts_error ? 'unavailable' : 'ok';
}

/** Share of a node's capacity in use, 0 to 1; null when the node reports no capacity. */
export function share(used: number | undefined, total: number | undefined) {
	if (!total) return null;
	return Math.min(1, Math.max(0, (used ?? 0) / total));
}

const UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];

export function formatBytes(n: number): string {
	let v = n;
	let i = 0;
	while (v >= 1024 && i < UNITS.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${UNITS[i]}`;
}

export function formatCores(c: number): string {
	if (c <= 0) return '0';
	if (c < 1) return `${Math.round(c * 1000)}m`;
	return c.toFixed(c < 10 ? 2 : 1);
}

export function formatRate(bps: number): string {
	return `${formatBytes(bps)}/s`;
}

/** The server sends 0 for a series it could not read; no running node uses 0. */
const wasRead = (used: number, total: number) => used > 0 && total > 0;

/** Use across the nodes that were read, and how many those are. */
function usage(pairs: Array<[used: number, total: number]>) {
	const read = pairs.filter(([used, total]) => wasRead(used, total));
	const sum = (i: 0 | 1) => read.reduce((t, p) => t + p[i], 0);
	return {
		percent: read.length ? Math.round((sum(0) / sum(1)) * 1000) / 10 : null,
		nodes: read.length,
	};
}

function load(
	label: string,
	used: number,
	total: number,
	format: (n: number) => string,
	unit = '',
): Load {
	const s = wasRead(used, total) ? share(used, total) : null;
	if (s === null) return { label, percent: null, text: '—' };
	const percent = Math.round(s * 1000) / 10;
	return {
		label,
		percent,
		text: `${format(used)} of ${format(total)}${unit}`,
		tone: loadTone(percent),
	};
}

const nodeLoads = (n: ClusterNode): NodeLoads => ({
	name: n.name,
	os: n.os_image,
	loads: [
		load('CPU', n.cpu_used_cores, n.cpu_cores, formatCores, ' cores'),
		load('Memory', n.memory_used_bytes, n.memory_bytes, formatBytes),
		load('Disk', n.disk_used_bytes, n.disk_bytes, formatBytes),
	],
});

/** Holds a node's place until one is read. */
export const NO_NODE: NodeLoads = {
	name: '—',
	os: '',
	loads: ['CPU', 'Memory', 'Disk'].map((label) => ({
		label,
		percent: null,
		text: '—',
	})),
};

export function monitor(o: ClusterOverview): Monitor {
	const nodes = o.nodes ?? [];
	const cpu = usage(nodes.map((n) => [n.cpu_used_cores, n.cpu_cores]));
	const memory = usage(nodes.map((n) => [n.memory_used_bytes, n.memory_bytes]));
	return {
		nodes: nodes.length || null,
		cpuPercent: cpu.percent,
		cpuNodes: cpu.nodes,
		memoryPercent: memory.percent,
		memoryNodes: memory.nodes,
		pods: nodes.reduce((t, n) => t + n.pods, 0) || null,
		namespaces: o.namespaces?.length || null,
		peers: o.peers?.length || null,
		hosts: nodes.map(nodeLoads),
		status: clusterStatus(o),
	};
}
