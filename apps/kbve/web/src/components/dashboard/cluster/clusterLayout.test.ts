import { describe, expect, it } from 'vitest';
import type {
	ClusterNamespaceUsage,
	ClusterWorkloadUsage,
} from '@kbve/proto/platform-schema';
import { layoutCluster, layoutWorkloads, type Disc } from './clusterLayout';
import { formatBytes, formatCores, health } from './clusterService';

const ns = (name: string, mib: number): ClusterNamespaceUsage => ({
	name,
	memory_bytes: mib * 1024 * 1024,
	cpu_cores: 0,
	pods: 1,
	ready_pods: 1,
	restarts: 0,
	memory_request_bytes: 0,
	memory_limit_bytes: 0,
});

const wl = (name: string, mib: number): ClusterWorkloadUsage => ({
	kind: 'Deployment',
	name,
	memory_bytes: mib * 1024 * 1024,
	cpu_cores: 0,
	pods: 1,
	ready_pods: 1,
	restarts: 0,
	memory_request_bytes: 0,
	memory_limit_bytes: 0,
	cpu_request_cores: 0,
	cpu_limit_cores: 0,
});

function overlaps(discs: Disc[]): string[] {
	const bad: string[] = [];
	for (let i = 0; i < discs.length; i++)
		for (let j = i + 1; j < discs.length; j++) {
			const [a, b] = [discs[i], discs[j]];
			if (Math.hypot(a.x - b.x, a.y - b.y) < a.r + b.r)
				bad.push(`${a.id}/${b.id}`);
		}
	return bad;
}

describe('layoutCluster', () => {
	it('puts the heaviest namespace at the top and keeps every namespace apart', () => {
		const many = Array.from({ length: 48 }, (_, i) =>
			ns(`ns-${i}`, (i * 37) % 4000),
		);
		const l = layoutCluster([], many, []);
		expect(overlaps(l.namespaces)).toEqual([]);
		const top = l.namespaces[0];
		expect(top.id).toBe('ns-47');
		expect(top.x).toBeGreaterThan(0);
		expect(top.y).toBeGreaterThan(l.ring.y * 0.9);
	});

	it('keeps namespaces clear of the node and peers outside the ring', () => {
		const l = layoutCluster(
			[{ name: 'talos' } as never],
			[ns('kbve', 348), ns('monitoring', 2000)],
			[{ name: 'air' } as never, { name: 'mbp' } as never],
		);
		expect(overlaps([...l.nodes, ...l.namespaces, ...l.peers])).toEqual([]);
		for (const p of l.peers)
			expect((p.x / l.ring.x) ** 2 + (p.y / l.ring.y) ** 2).toBeGreaterThan(1);
	});

	it('does not grow the ring for nodes that crowd each other', () => {
		const nodes = Array.from(
			{ length: 8 },
			(_, i) => ({ name: `n${i}` }) as never,
		);
		const many = Array.from({ length: 10 }, (_, i) => ns(`ns-${i}`, 200 * i));
		const l = layoutCluster(nodes, many, [], 1);
		expect(overlaps([...l.nodes, ...l.namespaces])).toEqual([]);
		// Ten small namespaces clear eight nodes on the first, smallest ring.
		expect(l.ring.y).toBe(240);
		for (const d of l.namespaces)
			expect((d.x / l.ring.x) ** 2 + (d.y / l.ring.y) ** 2).toBeCloseTo(1, 2);
	});

	it('grows the ring until every namespace fits, however many there are', () => {
		const many = Array.from({ length: 2000 }, (_, i) => ns(`ns-${i}`, 6000));
		const l = layoutCluster([{ name: 'talos' } as never], many, []);
		expect(l.namespaces).toHaveLength(2000);
		expect(overlaps([...l.nodes, ...l.namespaces])).toEqual([]);
	});

	it('grows the ring until peers clear each other', () => {
		const peers = Array.from({ length: 64 }, (_, i) => ({ name: `p${i}` }) as never);
		const l = layoutCluster([{ name: 'talos' } as never], [ns('a', 0)], peers, 0.75);
		expect(overlaps(l.peers)).toEqual([]);
	});

	// The stage beside the 380 px panel at 1440 and 1920 px windows, and a phone.
	it.each([
		['1440', 1010, 700],
		['1920', 1490, 700],
		['phone', 380, 500],
	])('fills a %s px stage without overlap', (_, w, h) => {
		const many = Array.from({ length: 48 }, (_, i) =>
			ns(`ns-${i}`, (i * 37) % 4000),
		);
		const peers = ['air', 'mbp', 'gmktec', 'pi'].map((name) => ({ name }) as never);
		const l = layoutCluster([{ name: 'talos' } as never], many, peers, w / h);
		expect(overlaps([...l.nodes, ...l.namespaces, ...l.peers])).toEqual([]);
		const zoom = Math.min(w / l.extent.x, h / l.extent.y) / 2;
		expect((2 * l.extent.x * zoom) / w).toBeGreaterThan(0.95);
		expect((2 * l.extent.y * zoom) / h).toBeGreaterThan(w / h < 1 ? 0.7 : 0.95);
		const xs = l.namespaces.map((d) => d.x);
		expect(Math.max(...xs) - Math.min(...xs)).toBeGreaterThan(l.ring.x * 1.6);
	});
});

describe('layoutWorkloads', () => {
	it('packs workloads without overlap around the centre', () => {
		const ws = Array.from({ length: 30 }, (_, i) =>
			wl(`w-${i}`, (i * 53) % 900),
		);
		const { discs, radius } = layoutWorkloads(100, -50, ws);
		expect(overlaps(discs)).toEqual([]);
		for (const d of discs)
			expect(Math.hypot(d.x - 100, d.y + 50) + d.r).toBeLessThanOrEqual(radius);
	});
});

describe('formatting', () => {
	it('reads bytes and cores the way the panel shows them', () => {
		expect(formatBytes(17_768_448)).toBe('16.9 MiB');
		expect(formatBytes(608_112_656_384)).toBe('566 GiB');
		expect(formatCores(0.05)).toBe('50m');
		expect(formatCores(3.456)).toBe('3.46');
	});

	it('calls a workload bad only when it has pods and none ready', () => {
		expect(health({ pods: 0, ready_pods: 0, restarts: 0 })).toBe('idle');
		expect(health({ pods: 2, ready_pods: 0, restarts: 0 })).toBe('bad');
		expect(health({ pods: 2, ready_pods: 2, restarts: 1 })).toBe('warn');
		expect(health({ pods: 2, ready_pods: 2, restarts: 0 })).toBe('ok');
	});
});
