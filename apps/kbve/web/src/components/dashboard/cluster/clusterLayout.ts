import type {
	ClusterNamespaceUsage,
	ClusterNode,
	ClusterPeer,
	ClusterWorkloadUsage,
} from '@kbve/proto/platform-schema';

export interface Disc {
	id: string;
	x: number;
	y: number;
	r: number;
}

export const NODE_R = 70;
const NS_GAP = 14;
const NS_MIN_RING = 300;
const PEER_GAP = 170;
const MIB = 1024 * 1024;

/** Area tracks memory: a namespace at 1 GiB is about 30 units across, one near zero still clickable. */
export function namespaceRadius(memoryBytes: number): number {
	return Math.min(70, Math.max(9, Math.sqrt(memoryBytes / MIB) * 0.95));
}

export function workloadRadius(memoryBytes: number): number {
	return Math.min(40, Math.max(4, Math.sqrt(memoryBytes / MIB) * 0.8));
}

export interface ClusterLayout {
	nodes: Disc[];
	namespaces: Disc[];
	peers: Disc[];
	/** Semi-axes of the namespace ring. */
	ring: { x: number; y: number };
	/** Half the width and height the whole layout needs, labels included. */
	extent: { x: number; y: number };
}

const SAMPLES = 720;

/** Points `along` an ellipse by arc length, clockwise from the top. */
function onEllipse(rx: number, ry: number) {
	const len = [0];
	let [px, py] = [0, ry];
	for (let i = 1; i <= SAMPLES; i++) {
		const t = Math.PI / 2 - (i / SAMPLES) * Math.PI * 2;
		const [x, y] = [Math.cos(t) * rx, Math.sin(t) * ry];
		len.push(len[i - 1] + Math.hypot(x - px, y - py));
		[px, py] = [x, y];
	}
	const perimeter = len[SAMPLES];
	const at = (along: number) => {
		const d = ((along % perimeter) + perimeter) % perimeter;
		let i = 1;
		while (i < SAMPLES && len[i] < d) i++;
		const f = (d - len[i - 1]) / Math.max(len[i] - len[i - 1], 1e-9);
		const t = Math.PI / 2 - ((i - 1 + f) / SAMPLES) * Math.PI * 2;
		return { x: Math.cos(t) * rx, y: Math.sin(t) * ry };
	};
	return { perimeter, at };
}

/** Every `moving` disc clears the others and every `fixed` one; fixed pairs are not the ring's to fix. */
function apart(fixed: Disc[], moving: Disc[], gap: number): boolean {
	const near = (a: Disc, b: Disc) =>
		Math.hypot(a.x - b.x, a.y - b.y) < a.r + b.r + gap;
	return moving.every(
		(a, i) =>
			!fixed.some((b) => near(a, b)) &&
			!moving.slice(i + 1).some((b) => near(a, b)),
	);
}

/**
 * Nodes in the middle, namespaces evenly round an ellipse as wide as the
 * stage's `aspect` (width / height), heaviest first from the top, peers outside.
 */
export function layoutCluster(
	nodes: ClusterNode[],
	namespaces: ClusterNamespaceUsage[],
	peers: ClusterPeer[],
	aspect = 1,
): ClusterLayout {
	const stretch = Math.min(2.6, Math.max(0.75, aspect));
	const nodeDiscs = nodes.map((n, i) => {
		if (nodes.length === 1) return { id: n.name, x: 0, y: 0, r: NODE_R };
		const a = (i / nodes.length) * Math.PI * 2;
		return {
			id: n.name,
			x: Math.cos(a) * NODE_R * 1.6,
			y: Math.sin(a) * NODE_R * 1.6,
			r: NODE_R * 0.6,
		};
	});

	const sorted = [...namespaces].sort(
		(a, b) => b.memory_bytes - a.memory_bytes || a.name.localeCompare(b.name),
	);
	const radii = sorted.map((n) => namespaceRadius(n.memory_bytes));
	const biggest = Math.max(...radii, 0);
	const span = radii.reduce((s, r) => s + 2 * r + NS_GAP, 0);
	const out = biggest + PEER_GAP;
	const pad = (peers.length ? out + 16 : Math.max(biggest, NODE_R)) + 40;
	const clear = NODE_R + biggest + NS_GAP;
	const wide = (ry: number) => Math.max(clear, (ry + pad) * stretch - pad);
	let ry = Math.max(NS_MIN_RING * 0.8, clear);
	const outside = (rx: number, ry: number): Disc[] =>
		peers.map((p, i) => {
			const a =
				Math.PI / 2 +
				Math.PI / Math.max(peers.length, 1) +
				(i / Math.max(peers.length, 1)) * Math.PI * 2;
			return {
				id: p.name,
				x: Math.cos(a) * (rx + out),
				y: Math.sin(a) * (ry + out),
				r: 16,
			};
		});
	let nsDiscs: Disc[] = [];
	let peerDiscs: Disc[] = [];
	for (let tries = 1; ; tries++) {
		const e = onEllipse(wide(ry), ry);
		if (e.perimeter < span) {
			ry *= Math.max(1.06, span / e.perimeter);
			tries--;
			continue;
		}
		const spare = (e.perimeter - span) / Math.max(sorted.length, 1);
		let along = 0;
		nsDiscs = sorted.map((n, i) => {
			const r = radii[i];
			const p = e.at(along + r + spare / 2);
			along += 2 * r + NS_GAP + spare;
			return { id: n.name, x: p.x, y: p.y, r };
		});
		peerDiscs = outside(wide(ry), ry);
		if (
			(apart(nodeDiscs, nsDiscs, NS_GAP / 2) && apart([], peerDiscs, 0)) ||
			tries === 80
		)
			break;
		ry *= 1.06;
	}
	const rx = wide(ry);

	return {
		nodes: nodeDiscs,
		namespaces: nsDiscs,
		peers: peerDiscs,
		ring: { x: rx, y: ry },
		extent: { x: rx + pad, y: ry + pad },
	};
}

const GOLDEN = Math.PI * (3 - Math.sqrt(5));

/**
 * Workloads packed on a sunflower spiral around their namespace, heaviest at
 * the centre; the spacing grows with the largest dot so none overlap.
 */
export function layoutWorkloads(
	cx: number,
	cy: number,
	workloads: ClusterWorkloadUsage[],
): { discs: Disc[]; radius: number } {
	const sorted = [...workloads].sort(
		(a, b) => b.memory_bytes - a.memory_bytes || a.name.localeCompare(b.name),
	);
	const radii = sorted.map((w) => workloadRadius(w.memory_bytes));
	const step = (Math.max(...radii, 4) + 3) * 1.6;
	let radius = 0;
	const discs = sorted.map((w, i) => {
		const d = i === 0 ? 0 : step * Math.sqrt(i + 0.5);
		const a = i * GOLDEN;
		radius = Math.max(radius, d + radii[i]);
		return {
			id: `${w.kind}/${w.name}`,
			x: cx + Math.cos(a) * d,
			y: cy + Math.sin(a) * d,
			r: radii[i],
		};
	});
	return { discs, radius: radius + 12 };
}
