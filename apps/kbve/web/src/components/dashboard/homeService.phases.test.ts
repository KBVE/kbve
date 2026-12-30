// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';

const auth = vi.hoisted(() => ({ flags: 0, token: 'tok' }));
vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: () => ({
		getSession: async () => ({ session: { access_token: auth.token } }),
	}),
	resolveStaffFlag: vi.fn(),
	SUPABASE_URL: 'https://sb.test',
	SUPABASE_ANON_KEY: 'anon',
}));
vi.mock('@/lib/dashProxyBase', () => ({ DASH_PROXY_BASE: '/dash' }));
vi.mock('@kbve/droid/state/toasts', () => ({ addToast: vi.fn() }));
vi.mock('@kbve/droid/state/auth', () => ({
	$auth: { get: () => ({ tone: 'auth', flags: auth.flags, id: 'u' }), subscribe: vi.fn() },
	AuthFlags: { STAFF: 0b1000 },
	hasAuthFlag: (f: number, b: number) => (f & b) === b,
}));

const calls: string[] = [];
const PUBLIC_JSON = [
	'/data/dashboard/security.json',
	'/data/dashboard/kanban.json',
	'/data/dashboard/report.json',
	'/data/dashboard/releases.json',
	'/data/dashboard/deps.json',
	'/graphify/projects.json',
];

beforeEach(() => {
	calls.length = 0;
	localStorage.clear();
	auth.flags = 0;
	auth.token = 'tok';
	vi.resetModules();
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string, init?: { method?: string }) => {
			calls.push(`${init?.method ?? 'GET'} ${url}`);
			if (url === '/dash/dashboard/edge/proxy/health')
				return Response.json({ functions: [{ name: 'health' }, { name: 'a' }] });
			return Response.json({ generated_at: new Date().toISOString(), summary: {} });
		}),
	);
});

async function load() {
	return (await import('./homeService')).homeService;
}

const count = (needle: string) => calls.filter((c) => c.includes(needle)).length;
const staffCalls = () => calls.filter((c) => c.includes('/proxy'));

describe('fetch phases', () => {
	it('requests each public json once and asks nothing of edge for anonymous visitors', async () => {
		const svc = await load();
		await svc.fetchPublic();
		await svc.fetchStaff();
		for (const u of PUBLIC_JSON) expect(count(u), u).toBe(1);
		expect(count('health')).toBe(0);
		expect(calls.some((c) => c.startsWith('OPTIONS'))).toBe(false);
		expect(staffCalls()).toEqual([]);
		expect(svc.$edgeStatus.get()).toBe('unavailable');
		expect(svc.$grafana.get()).toBeNull();
		expect(svc.$grafanaStatus.get()).toBe('unavailable');
	});

	it('runs only the staff delta, including the sweep, when the flag lands late', async () => {
		const svc = await load();
		await svc.fetchPublic();
		const before = calls.length;
		auth.flags = 0b1000;
		await svc.fetchStaff();
		const delta = calls.slice(before);
		for (const u of PUBLIC_JSON) expect(delta.some((c) => c.includes(u)), u).toBe(false);
		expect(delta.some((c) => c.startsWith('OPTIONS'))).toBe(true);
		expect(delta.some((c) => c.includes('/proxy'))).toBe(true);
	});

	it('asks ROWS nothing for ChuckRPG players, whose zones tell Prometheus', async () => {
		const svc = await load();
		auth.flags = 0b1000;
		await svc.fetchStaff();
		expect(count('/api/System/ActivePlayers')).toBe(0);
	});

	it('keeps loading true until the last overlapping phase settles', async () => {
		const svc = await load();
		auth.flags = 0b1000;
		const states: boolean[] = [];
		svc.$loading.listen((v) => states.push(v));
		await svc.fetchAll();
		expect(states.filter((v) => v === false)).toHaveLength(1);
		expect(svc.$loading.get()).toBe(false);
		expect(svc.$lastUpdated.get()).toBeInstanceOf(Date);
	});

	it('refresh forces every public feed past the cache', async () => {
		const svc = await load();
		await svc.fetchPublic();
		await svc.fetchPublic();
		expect(count('/data/dashboard/kanban.json')).toBe(1);
		await svc.fetchAll({ force: true });
		expect(count('/data/dashboard/kanban.json')).toBe(2);
	});

	it('asks with the session of the moment, not the token of the last refresh', async () => {
		const svc = await load();
		auth.flags = 0b1000;
		await svc.fetchStaff();
		auth.token = 'renewed';
		vi.mocked(fetch).mockClear();
		await svc.fetchStaff({ force: true });
		const sent = vi
			.mocked(fetch)
			.mock.calls.map(([, init]) => (init?.headers as Record<string, string> | undefined)?.Authorization)
			.filter(Boolean);
		expect(sent.length).toBeGreaterThan(0);
		expect(new Set(sent)).toEqual(new Set(['Bearer renewed']));
	});

	it('reads as checking, not unavailable, while the token is read', async () => {
		const svc = await load();
		await svc.fetchStaff();
		auth.flags = 0b1000;
		const done = svc.fetchStaff();
		expect(svc.$grafanaStatus.get()).toBe('loading');
		expect(svc.$loading.get()).toBe(true);
		await done;
	});
});

describe('the cluster status', () => {
	const usage = { memory_bytes: 0, cpu_cores: 0, restarts: 0, memory_request_bytes: 0, memory_limit_bytes: 0 };
	const node = {
		name: 'n', os_image: '', kernel_version: '', kubelet_version: '', internal_ip: '',
		cpu_cores: 1, cpu_used_cores: 1, memory_bytes: 1, memory_used_bytes: 1, disk_bytes: 1, disk_used_bytes: 1,
		pods: 1, wg_rx_rate: 0, wg_tx_rate: 0, net_rx_rate: 0, net_tx_rate: 0,
	};

	const ns = (pods: number, ready_pods: number) => ({ ...usage, name: 'a', pods, ready_pods });
	const read = (nodes: unknown[], namespaces: unknown[]) => () =>
		Response.json({ nodes, namespaces, generated_at: 0 });

	it.each([
		['every pod ready', read([node], [ns(2, 2)]), 'ok', false],
		['some pods ready', read([node], [ns(2, 1)]), 'degraded', false],
		['no pod ready', read([node], [ns(2, 0)]), 'error', false],
		['no namespaces', read([node], []), 'unavailable', false],
		['no pods in any namespace', read([node], [ns(0, 0)]), 'unavailable', false],
		['no nodes', read([], []), 'unavailable', false],
		['a 500', () => new Response('', { status: 500 }), 'error', true],
		['a 503', () => new Response('', { status: 503 }), 'unavailable', true],
	])('with %s, only a failed read is toasted', async (_, overview, status, toasted) => {
		const other = vi.mocked(fetch).getMockImplementation()!;
		vi.mocked(fetch).mockImplementation(async (url, init) =>
			String(url).endsWith('/cluster/v1/overview') ? overview() : other(url, init),
		);
		const { addToast } = await import('@kbve/droid/state/toasts');
		vi.mocked(addToast).mockClear();
		const svc = await load();
		auth.flags = 0b1000;
		await svc.fetchStaff();
		expect(svc.$grafanaStatus.get()).toBe(status);
		const said = vi.mocked(addToast).mock.calls.map(([t]) => t.message).join();
		expect(said.includes('Grafana')).toBe(toasted);
	});
});

describe('overall verdict', () => {
	const STAFF = [
		'$grafanaStatus',
		'$argoStatus',
		'$edgeStatus',
		'$clickhouseStatus',
		'$telemetryStatus',
		'$gameOpsStatus',
		'$vmStatus',
		'$forgejoStatus',
	] as const;

	it.each(STAFF)('is not all operational, nor settled, against %s', async (name) => {
		const svc = await load();
		svc.$isStaff.set(true);
		svc.$securityStatus.set('ok');
		for (const s of STAFF) svc[s].set('ok');
		expect(svc.$allOk.get()).toBe(true);
		svc[name].set('error');
		expect(svc.$allOk.get()).toBe(false);
		expect(svc.$anyError.get()).toBe(true);
		svc[name].set('loading');
		expect(svc.$anyLoading.get()).toBe(true);
		svc.$isStaff.set(false);
		expect(svc.$allOk.get()).toBe(true);
	});
});
