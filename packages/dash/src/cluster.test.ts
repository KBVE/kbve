import { describe, expect, it } from 'vitest';
import {
	cardView,
	clusterStatus,
	monitor,
	fetchClusterOverview,
	health,
	share,
	troubled,
	type DashGet,
} from './index';

const node = (name: string) => ({
	name,
	os_image: 'Talos (v1.14.5)',
	kernel_version: '6.18',
	kubelet_version: 'v1.36.6',
	internal_ip: '10.0.0.2',
	cpu_cores: 16,
	cpu_used_cores: 4,
	memory_bytes: 64,
	memory_used_bytes: 32,
	disk_bytes: 100,
	disk_used_bytes: 40,
	pods: 120,
	wg_rx_rate: 0,
	wg_tx_rate: 0,
	net_rx_rate: 0,
	net_tx_rate: 0,
});

const ns = (name: string, pods: number, ready_pods: number, restarts = 0) => ({
	name,
	pods,
	ready_pods,
	restarts,
	memory_bytes: 0,
	cpu_cores: 0,
	memory_request_bytes: 0,
	memory_limit_bytes: 0,
});

describe('fetchClusterOverview', () => {
	it('posts the empty request and parses the proto shape', async () => {
		let sent: RequestInit | undefined;
		const get: DashGet = async (_p, init) => {
			sent = init;
			return new Response(
				JSON.stringify({
					nodes: [node('talos')],
					generated_at: 1797000000,
				}),
			);
		};
		const o = await fetchClusterOverview(get);
		expect(sent?.method).toBe('POST');
		expect(o?.nodes?.[0]?.name).toBe('talos');
	});

	it('answers null on a shape the proto does not allow', async () => {
		const get: DashGet = async () =>
			new Response(JSON.stringify({ nodes: 'nope' }));
		expect(await fetchClusterOverview(get)).toBeNull();
	});
});

describe('cluster health', () => {
	it('grades namespaces by readiness and restarts', () => {
		expect(health({ pods: 0 })).toBe('idle');
		expect(health({ pods: 2, ready_pods: 0 })).toBe('bad');
		expect(health({ pods: 2, ready_pods: 2, restarts: 1 })).toBe('warn');
		expect(health({ pods: 2, ready_pods: 2 })).toBe('ok');
	});

	it('lists the troubled worst first and grades the cluster on them', () => {
		const namespaces = [ns('a', 2, 2, 3), ns('b', 1, 0), ns('c', 1, 1)];
		expect(troubled(namespaces).map((n) => n.name)).toEqual(['b', 'a']);
		expect(
			clusterStatus({ nodes: [node('n')], namespaces, generated_at: 0 }),
		).toBe('error');
	});

	it.each([
		['every pod ready', [ns('a', 2, 2)], 'ok'],
		['a namespace with no pods', [ns('a', 2, 2), ns('b', 0, 0)], 'ok'],
		['one restart in the hour', [ns('a', 2, 2, 1)], 'degraded'],
		['one of two pods ready', [ns('a', 2, 1)], 'degraded'],
		['no pod ready', [ns('a', 2, 0)], 'error'],
		['one down among degraded', [ns('a', 2, 1), ns('b', 1, 0)], 'error'],
	])('is judged with %s', (_, namespaces, status) => {
		const o = { nodes: [node('n')], namespaces, generated_at: 0 };
		expect(clusterStatus(o)).toBe(status);
		expect(monitor(o).status).toBe(status);
	});

	it('claims no health without nodes or namespaces to judge', () => {
		const nodes = [node('n')];
		const namespaces = [ns('a', 1, 1)];
		for (const o of [
			{},
			{ nodes },
			{ nodes, namespaces: [] },
			{ namespaces },
			{ nodes: [], namespaces },
			{ nodes, namespaces: [ns('a', 0, 0), ns('b', 0, 0)] },
		])
			expect(clusterStatus({ ...o, generated_at: 0 })).toBe('unavailable');
	});

	it('claims no health for pods whose restarts were not read', () => {
		const judge = (ready: number) =>
			clusterStatus({
				nodes: [node('n')],
				namespaces: [ns('a', 2, ready)],
				generated_at: 0,
				restarts_error: 'no restart counts',
			});
		expect(judge(2)).toBe('unavailable');
		expect(judge(1)).toBe('degraded');
		expect(judge(0)).toBe('error');
	});

	it('clamps shares and refuses an empty capacity', () => {
		expect(share(5, 10)).toBe(0.5);
		expect(share(20, 10)).toBe(1);
		expect(share(1, 0)).toBeNull();
	});
});

describe('monitor', () => {
	it('sums the nodes into the Monitoring figures', () => {
		expect(
			monitor({ nodes: [node('a'), node('b')], generated_at: 0 }),
		).toMatchObject({
			nodes: 2,
			cpuPercent: 25,
			memoryPercent: 50,
			pods: 240,
		});
		expect(monitor({ generated_at: 0 }).cpuPercent).toBeNull();
	});

	const busy = { cpu_used_cores: 15, memory_used_bytes: 60 };
	const unread = {
		cpu_used_cores: 0,
		memory_used_bytes: 0,
		disk_bytes: 0,
		disk_used_bytes: 0,
	};
	const shown = (nodes: ReturnType<typeof node>[]) => {
		const o = { nodes, namespaces: [ns('a', 1, 1)], generated_at: 0 };
		return cardView('grafana', clusterStatus(o), monitor(o)).metrics.map(
			(m) => [m.label, m.value, m.tone],
		);
	};

	it('dashes CPU and memory with node-exporter down', () => {
		expect(
			shown([{ ...node('a'), ...unread }, { ...node('b'), ...unread }]),
		).toEqual([
			['Nodes', 2, undefined],
			['CPU', '—', undefined],
			['Memory', '—', undefined],
			['Pods', 240, undefined],
			['Namespaces', 1, undefined],
			['WireGuard peers', '—', undefined],
		]);
	});

	it('averages only the nodes it read, and says how many', () => {
		const rows = shown([
			{ ...node('a'), ...busy },
			{ ...node('b'), ...unread },
		]);
		expect(rows.slice(1, 3)).toEqual([
			['CPU (1 of 2 nodes)', 93.8, 'bad'],
			['Memory (1 of 2 nodes)', 93.8, 'bad'],
		]);
	});

	it('counts the nodes read for CPU and memory apart', () => {
		const rows = shown([
			{ ...node('a'), ...busy },
			{ ...node('b'), memory_bytes: 0 },
		]);
		expect(rows.slice(1, 3)).toEqual([
			['CPU', 59.4, 'ok'],
			['Memory (1 of 2 nodes)', 93.8, 'bad'],
		]);
	});

	it('dashes nodes and pods when there are none to count', () => {
		for (const o of [
			{ generated_at: 0 },
			{ nodes: [], namespaces: [ns('a', 0, 0)], generated_at: 0 },
		]) {
			const v = cardView('grafana', clusterStatus(o), monitor(o));
			expect([v.metrics[0].value, v.metrics[3].value]).toEqual(['—', '—']);
		}
	});

	it('dashes pods the server could not count on the nodes it has', () => {
		const rows = shown([{ ...node('a'), pods: 0 }]);
		expect(rows[0]).toEqual(['Nodes', 1, undefined]);
		expect(rows[3]).toEqual(['Pods', '—', undefined]);
	});

	it('keeps a load that was read and rounds to zero', () => {
		const rows = shown([{ ...node('a'), cpu_used_cores: 0.001 }]);
		expect(rows[1]).toEqual(['CPU', 0, 'ok']);
	});

	it("reads each node's image and its CPU, memory and disk", () => {
		const n = { ...node('talos'), disk_used_bytes: 85, memory_used_bytes: 46 };
		expect(monitor({ nodes: [n], generated_at: 0 }).hosts).toEqual([
			{
				name: 'talos',
				os: 'Talos (v1.14.5)',
				loads: [
					{ label: 'CPU', percent: 25, text: '4.00 of 16.0 cores', tone: 'ok' },
					{ label: 'Memory', percent: 71.9, text: '46 B of 64 B', tone: 'warn' },
					{ label: 'Disk', percent: 85, text: '85 B of 100 B', tone: 'bad' },
				],
			},
		]);
	});

	it('leaves a load the server could not read empty, not zero', () => {
		const n = {
			...node('talos'),
			cpu_used_cores: 0,
			memory_bytes: 0,
			disk_bytes: 0,
			disk_used_bytes: 0,
		};
		const [host] = monitor({ nodes: [n], generated_at: 0 }).hosts;
		expect(host.loads.map((l) => [l.percent, l.text, l.tone])).toEqual(
			Array(3).fill([null, '—', undefined]),
		);
	});

	it('counts namespaces and peers, and says when it has none to count', () => {
		const some = monitor({
			namespaces: [ns('a', 1, 1), ns('b', 1, 1)],
			peers: [{ name: 'mbp', allowed_ips: '', rx_rate: 0, tx_rate: 0 }],
			generated_at: 0,
		});
		expect([some.namespaces, some.peers]).toEqual([2, 1]);
		const none = monitor({ namespaces: [], generated_at: 0 });
		expect([none.namespaces, none.peers]).toEqual([null, null]);
	});
});
