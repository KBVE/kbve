import { esc } from './html';
export interface RawReplica {
	running?: boolean;
	hostId?: string;
	diskPath?: string;
	failedAt?: string;
}

export interface RawVolume {
	name: string;
	size?: string;
	state?: string;
	robustness?: string;
	numberOfReplicas?: number;
	kubernetesStatus?: {
		namespace?: string;
		pvcName?: string;
		workloadsStatus?: { podName?: string; workloadName?: string }[] | null;
	};
	replicas?: RawReplica[] | null;
	controllers?: { actualSize?: string; hostId?: string }[] | null;
}

export interface RawDisk {
	path?: string;
	storageMaximum?: number;
	storageAvailable?: number;
	storageScheduled?: number;
	storageReserved?: number;
}

export interface RawNode {
	name?: string;
	id?: string;
	disks?: Record<string, RawDisk> | null;
}

export type VolumeHealth = 'healthy' | 'degraded' | 'detached' | 'faulted';

export interface Volume {
	name: string;
	claim: string;
	health: VolumeHealth;
	sizeBytes: number;
	usedBytes: number;
	node: string;
	disk: string;
	staleReplicas: number;
	workloads: string;
}

export interface Disk {
	key: string;
	node: string;
	label: string;
	path: string;
	maxBytes: number;
	availableBytes: number;
	scheduledBytes: number;
	reservedBytes: number;
}

export const DASH = '—';

export function formatBytesBin(bytes: number): string {
	if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
	if (bytes < 1024) return `${bytes} B`;
	const kib = bytes / 1024;
	if (kib < 1024) return `${kib.toFixed(1)} KiB`;
	const mib = kib / 1024;
	if (mib < 1024) return `${mib.toFixed(1)} MiB`;
	const gib = mib / 1024;
	if (gib < 1024) return `${gib.toFixed(1)} GiB`;
	return `${(gib / 1024).toFixed(2)} TiB`;
}

export function diskLabel(path: string | undefined): string {
	if (!path) return 'unknown';
	if (path === '/var/lib/longhorn') return 'sda';
	const m = path.match(/longhorn-([a-z0-9]+)/);
	if (m) return m[1];
	const seg = path.split('/').filter(Boolean);
	return seg[seg.length - 1] ?? path;
}

export function volumeHealth(
	robustness: string | undefined,
	state: string | undefined,
	stale: number,
): VolumeHealth {
	if (robustness === 'faulted') return 'faulted';
	if (state === 'detached') return 'detached';
	if (robustness === 'healthy' && stale === 0) return 'healthy';
	return 'degraded';
}

export function toVolume(raw: RawVolume): Volume {
	const ks = raw.kubernetesStatus;
	const replicas = raw.replicas ?? [];
	const active = replicas.find((r) => r.running && r.diskPath);
	const stale = replicas.filter((r) => r.failedAt).length;
	const ctrl = raw.controllers?.[0];
	return {
		name: raw.name,
		claim:
			ks?.namespace && ks.pvcName ? `${ks.namespace}/${ks.pvcName}` : raw.name,
		health: volumeHealth(raw.robustness, raw.state, stale),
		sizeBytes: Number(raw.size ?? 0) || 0,
		usedBytes: Number(ctrl?.actualSize ?? 0) || 0,
		node: ctrl?.hostId || active?.hostId || replicas[0]?.hostId || DASH,
		disk: diskLabel(active?.diskPath ?? replicas[0]?.diskPath),
		staleReplicas: stale,
		workloads: (ks?.workloadsStatus ?? [])
			.map((w) => w.workloadName || w.podName || '')
			.filter(Boolean)
			.join(', '),
	};
}

export function toDisks(nodes: readonly RawNode[]): Disk[] {
	const out: Disk[] = [];
	for (const n of nodes) {
		const node = n.name ?? n.id ?? DASH;
		for (const [name, d] of Object.entries(n.disks ?? {})) {
			out.push({
				key: `${node}/${name}`,
				node,
				label: diskLabel(d.path),
				path: d.path ?? DASH,
				maxBytes: d.storageMaximum ?? 0,
				availableBytes: d.storageAvailable ?? 0,
				scheduledBytes: d.storageScheduled ?? 0,
				reservedBytes: d.storageReserved ?? 0,
			});
		}
	}
	return out.sort((a, b) => a.label.localeCompare(b.label));
}

export type DiskTone = 'ok' | 'warn' | 'crit' | 'muted';

export function diskTone(d: Disk): DiskTone {
	if (d.maxBytes <= 0) return 'muted';
	if (d.scheduledBytes > d.maxBytes) return 'crit';
	if (d.availableBytes < d.maxBytes * 0.15) return 'warn';
	return 'ok';
}

export type VolumeFilter =
	'all' | 'healthy' | 'degraded' | 'detached' | 'stale';

export const FILTERS: readonly [VolumeFilter, string][] = [
	['all', 'All'],
	['healthy', 'Healthy'],
	['degraded', 'Degraded'],
	['detached', 'Detached'],
	['stale', 'Stale replicas'],
];

const matches: Record<VolumeFilter, (v: Volume) => boolean> = {
	all: () => true,
	healthy: (v) => v.health === 'healthy',
	degraded: (v) => v.health === 'degraded' || v.health === 'faulted',
	detached: (v) => v.health === 'detached',
	stale: (v) => v.staleReplicas > 0,
};

export function filterVolumes(
	vols: readonly Volume[],
	filter: VolumeFilter,
	query: string,
): Volume[] {
	const q = query.trim().toLowerCase();
	return vols.filter(
		(v) =>
			matches[filter](v) &&
			(!q ||
				`${v.claim} ${v.name} ${v.health} ${v.disk} ${v.node} ${v.workloads}`
					.toLowerCase()
					.includes(q)),
	);
}

export function volumeCounts(
	vols: readonly Volume[],
): Record<VolumeFilter, number> {
	const out = {} as Record<VolumeFilter, number>;
	for (const [id] of FILTERS) out[id] = vols.filter(matches[id]).length;
	return out;
}

export const TILES = [
	{ id: 'volumes', label: 'Volumes' },
	{ id: 'healthy', label: 'Healthy' },
	{ id: 'degraded', label: 'Degraded' },
	{ id: 'detached', label: 'Detached' },
	{ id: 'stale', label: 'Stale replicas' },
	{ id: 'provisioned', label: 'Provisioned' },
	{ id: 'used', label: 'Used' },
] as const;

export type TileId = (typeof TILES)[number]['id'];

export function tileValues(
	vols: readonly Volume[] | null,
): Record<TileId, { value: string; tone: DiskTone }> {
	const t = (value: string, tone: DiskTone = 'muted') => ({ value, tone });
	if (!vols)
		return Object.fromEntries(TILES.map((x) => [x.id, t(DASH)])) as Record<
			TileId,
			{ value: string; tone: DiskTone }
		>;
	const c = volumeCounts(vols);
	const sum = (f: (v: Volume) => number) => vols.reduce((s, v) => s + f(v), 0);
	return {
		volumes: t(String(c.all), 'muted'),
		healthy: t(String(c.healthy), c.healthy ? 'ok' : 'muted'),
		degraded: t(String(c.degraded), c.degraded ? 'warn' : 'muted'),
		detached: t(String(c.detached)),
		stale: t(String(c.stale), c.stale ? 'crit' : 'muted'),
		provisioned: t(formatBytesBin(sum((v) => v.sizeBytes))),
		used: t(formatBytesBin(sum((v) => v.usedBytes))),
	};
}

const HEALTH_TONE: Record<VolumeHealth, DiskTone> = {
	healthy: 'ok',
	degraded: 'warn',
	detached: 'muted',
	faulted: 'crit',
};

export function volumeRowHtml(v: Volume): string {
	const tone = HEALTH_TONE[v.health];
	const meta = [
		formatBytesBin(v.sizeBytes) +
			(v.usedBytes > 0 ? ` · ${formatBytesBin(v.usedBytes)} used` : ''),
		v.disk,
		v.node,
		v.workloads,
	]
		.filter(Boolean)
		.join(' · ');
	return `<li class="st-vol" data-tone="${tone}"><span class="st-dot"></span><div class="st-vol__body"><div class="st-vol__head"><span class="st-vol__name" title="${esc(v.name)}">${esc(v.claim)}</span><span class="gf-badge" data-tone="${tone}">${v.health}</span>${v.staleReplicas ? `<span class="gf-badge" data-tone="crit">${v.staleReplicas} stale</span>` : ''}</div><p class="st-vol__meta">${esc(meta)}</p></div></li>`;
}

export function diskRowHtml(d: Disk): string {
	const pct =
		d.maxBytes > 0 ? Math.min(100, (d.scheduledBytes / d.maxBytes) * 100) : 0;
	return `<li class="st-disk" data-tone="${diskTone(d)}"><div class="st-disk__head"><span class="st-disk__name">${esc(d.label)}</span><span class="st-disk__sched">${formatBytesBin(d.scheduledBytes)} / ${formatBytesBin(d.maxBytes)} scheduled</span></div><div class="st-disk__bar"><span style="width:${pct.toFixed(1)}%"></span></div><p class="st-disk__meta">${esc(`${d.node} · ${d.path} · ${formatBytesBin(d.availableBytes)} free · ${formatBytesBin(d.reservedBytes)} reserved`)}</p></li>`;
}
