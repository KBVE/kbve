// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const session = vi.hoisted(() => ({ token: 'first' as string | null }));
vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));
vi.mock('./sessionFetch', () => ({ sessionToken: async () => session.token }));

type Call = { query: string; auth: string; path: string };
const calls: Call[] = [];
let answer: (c: Call) => Response | Promise<Response>;

const ok = (c: Call) =>
	Response.json({
		data: {
			result: c.path.endsWith('query_range')
				? [{ values: [[1, '10']] }]
				: [{ value: [1, '10'] }],
		},
	});

const load = async () => (await import('./grafanaService')).grafanaService;
const settled = async (gs: Awaited<ReturnType<typeof load>>) =>
	vi.waitFor(() => expect(gs.$refreshing.get()).toBe(false));

beforeEach(() => {
	calls.length = 0;
	localStorage.clear();
	localStorage.setItem('cache:grafana:ds-uid', 'prom');
	session.token = 'first';
	answer = ok;
	vi.resetModules();
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string, init: RequestInit) => {
			const c = {
				path: url,
				query: new URLSearchParams(String(init.body)).get('query') ?? '',
				auth: (init.headers as Record<string, string>)['Authorization'],
			};
			calls.push(c);
			return answer(c);
		}),
	);
});

describe('grafanaService fetches', () => {
	it('reads memory and disk over every node', async () => {
		const gs = await load();
		await gs.fetchMetrics('t', 'u', '6h', true);
		const usage = calls.filter((c) => /MemAvailable|filesystem_avail/.test(c.query));
		expect(usage.length).toBeGreaterThan(0);
		for (const c of usage) expect(c.query).toMatch(/sum\(.*\) \/ sum\(/);
		expect(gs.$snapshot.get().memory).toBe(10);
		expect(gs.$error.get()).toBeNull();
	});

	it('names failed queries, keeps the rest and caches nothing', async () => {
		answer = (c) => (c.query.includes('MemAvailable') ? new Response('', { status: 502 }) : ok(c));
		const gs = await load();
		await gs.fetchMetrics('t', 'u', '6h', true);
		expect(gs.$error.get()).toMatch(/^3 Prometheus queries failed \(HTTP 502\)$/);
		expect(gs.$snapshot.get().memory).toBeNull();
		expect(gs.$snapshot.get().cpu).toBe(10);
		expect(localStorage.getItem('cache:grafana:cluster:6h')).toBeNull();
	});

	it('names the window it asked for, and keeps it with the cached series', async () => {
		const gs = await load();
		await gs.fetchMetrics('t', 'u', '6h', true);
		const win = gs.$window.get()!;
		expect(win.end - win.start).toBe(21_600);
		expect(win.step).toBe(300);
		gs.$window.set(null);
		await gs.fetchMetrics('t', 'u', '6h');
		expect(gs.$fromCache.get()).toBe(true);
		expect(gs.$window.get()).toEqual(win);
	});

	it('gates the page when a query is forbidden', async () => {
		answer = () => new Response('', { status: 403 });
		const gs = await load();
		await gs.fetchMetrics('t', 'u', '6h', true);
		expect(gs.$state.get()).toBe('forbidden');
		expect(gs.$refreshing.get()).toBe(false);
	});

	it('refreshes with the token the session holds now', async () => {
		const gs = await load();
		gs.$userId.set('u');
		session.token = 'second';
		gs.refresh();
		await vi.waitFor(() => expect(calls.length).toBeGreaterThan(0));
		await settled(gs);
		expect(new Set(calls.map((c) => c.auth))).toEqual(new Set(['Bearer second']));
		expect(gs.$accessToken.get()).toBe('second');
	});

	it('loads a range picked mid-refresh and drops the older answer', async () => {
		const gs = await load();
		gs.$userId.set('u');
		let release = () => {};
		const held = new Promise<void>((r) => (release = r));
		answer = async (c) => {
			await held;
			return ok(c);
		};
		const old = gs.fetchMetrics('t', 'u', '6h', true);
		await vi.waitFor(() => expect(calls.length).toBeGreaterThan(0));
		answer = (c) =>
			Response.json({
				data: {
					result: c.path.endsWith('query_range')
						? [{ values: [[1, '77']] }]
						: [{ value: [1, '77'] }],
				},
			});
		gs.setTimeRange('1h');
		release();
		await old;
		await vi.waitFor(() => expect(localStorage.getItem('cache:grafana:cluster:1h')).not.toBeNull());
		await settled(gs);
		expect(gs.$timeRange.get()).toBe('1h');
		expect(localStorage.getItem('cache:grafana:cluster:6h')).toBeNull();
	});

	it("reads Prometheus' own alerts, without the ones that always fire", async () => {
		const alert = (alertname: string, severity: string, state = 'firing') => ({
			labels: { alertname, severity },
			annotations: {},
			state,
			activeAt: null,
			value: '1',
		});
		// Grafana answers its own rules with none: this cluster's rules are Prometheus'.
		answer = (c) =>
			Response.json({
				data: {
					alerts: c.path.includes('/datasources/proxy/uid/prom/')
						? [
								alert('KubeJobFailed', 'warning'),
								alert('Watchdog', 'none'),
								alert('CPUThrottlingHigh', 'info', 'pending'),
							]
						: [],
				},
			});
		const { fetchAlerts } = await import('./grafanaService');
		const snap = await fetchAlerts('t', 'u', true);
		expect(calls.map((c) => c.path)).toEqual([
			'/dashboard/grafana/proxy/api/datasources/proxy/uid/prom/api/v1/alerts',
		]);
		expect(snap?.alerts.map((a) => a.labels.alertname)).toEqual(['KubeJobFailed', 'CPUThrottlingHigh']);
		expect(snap?.firingCount).toBe(1);
	});
});
