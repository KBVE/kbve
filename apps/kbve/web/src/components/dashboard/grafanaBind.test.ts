// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { atom } from 'nanostores';

const fetchAlerts = vi.fn();

vi.mock('./grafanaService', async () => {
	const { atom } = await import('nanostores');
	return {
		RESOURCE_THRESHOLDS: { warn: 70, crit: 85 },
		EMPTY_SNAPSHOT: {},
		TIME_RANGE_KEYS: ['1h', '6h', '24h', '7d'],
		fetchAlerts: (...a: unknown[]) => fetchAlerts(...a),
		grafanaService: {
			$state: atom('loading'),
			$accessToken: atom(null),
			$userId: atom(null),
			$snapshot: atom({}),
			$window: atom(null),
			$timeSeries: atom([]),
			$k8sTimeSeries: atom([]),
			$networkTimeSeries: atom([]),
			$diskTimeSeries: atom([]),
			$trends: atom({}),
			$sparklines: atom({}),
			$fromCache: atom(false),
			$refreshing: atom(false),
			$error: atom(null),
			$timeRange: atom('6h'),
			$alerts: atom([]),
			$alertsFiring: atom(0),
			$alertsPending: atom(0),
			$alertsLoaded: atom(false),
			$alertsError: atom(null),
			initAuth: vi.fn(),
			refresh: vi.fn(),
			token: vi.fn(async () => 't'),
			setTimeRange: vi.fn(),
		},
	};
});

import { grafanaService as gs } from './grafanaService';
import { bindGrafana } from './grafanaBind';

type W = ReturnType<typeof atom<unknown>>;
const set = (a: unknown, v: unknown) => (a as W).set(v);
const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-grafana data-gf-view="loading">
		<button data-gf-range="1h"></button><button data-gf-range="6h"></button>
		<span data-gf-updated></span><button data-gf-refresh disabled></button>
		<div data-gf-tile="cpu"><span data-v></span><span data-u></span><span data-t></span><svg><path data-spark /></svg></div>
		<div data-gf-tile="failedPods"><span data-v></span><span data-u></span><span data-t></span><svg></svg></div>
		<figure data-gf-chart="cpumem"><b data-gf-last="cpu"></b><b data-gf-last="memory"></b>
			<svg><path data-gf-series="cpu" /><path data-gf-series="memory" /></svg><span data-gf-empty></span></figure>
		<figure data-gf-chart="network"><b data-gf-last="rx"></b><b data-gf-last="tx"></b>
			<span data-gf-y></span><span data-gf-y></span><span data-gf-y></span><span data-gf-y></span><span data-gf-y></span>
			<svg><path data-gf-series="rx" /><path data-gf-series="tx" /></svg>
			<span data-gf-x></span><span data-gf-x></span><span data-gf-x></span><span data-gf-empty></span></figure>
		<button data-gf-filter="all"><span data-gf-count="all"></span></button>
		<button data-gf-filter="firing"><span data-gf-count="firing"></span></button>
		<ul data-gf-alerts></ul><p data-gf-alerts-empty></p>
	</section>`;
	return document.querySelector('[data-grafana]')!;
}

describe('bindGrafana', () => {
	let root: HTMLElement;
	beforeEach(() => {
		root = page();
		set(gs.$state, 'loading');
		set(gs.$snapshot, {});
		set(gs.$timeSeries, []);
		set(gs.$alerts, []);
		set(gs.$alertsLoaded, false);
		fetchAlerts.mockReset();
		document.documentElement.setAttribute('data-staff-hint', '');
	});

	it('patches values into the written frame without adding elements', async () => {
		const off = bindGrafana(root);
		const before = root.querySelectorAll('*').length;
		set(gs.$state, 'authenticated');
		set(gs.$snapshot, { cpu: 42.04, failedPods: 0 });
		set(gs.$sparklines, {
			cpu: [
				{ t: 1, v: 10 },
				{ t: 2, v: 20 },
			],
		});
		set(gs.$timeSeries, [
			{ timestamp: 1, cpu: 10, memory: 50 },
			{ timestamp: 2, cpu: 30, memory: 55 },
		]);
		await flush();
		expect(root.dataset['gfView']).toBe('ready');
		expect(
			root.querySelector('[data-gf-tile="cpu"] [data-v]')!.textContent,
		).toBe('42.0');
		expect(
			root.querySelector('[data-gf-tile="cpu"] [data-u]')!.textContent,
		).toBe('%');
		expect(root.querySelector('[data-spark]')!.getAttribute('d')).toMatch(/^M/);
		expect(
			root.querySelector('[data-gf-series="memory"]')!.getAttribute('d'),
		).toMatch(/^M/);
		expect(root.querySelector('[data-gf-last="memory"]')!.textContent).toBe(
			'55.0%',
		);
		expect(root.querySelector<HTMLElement>('[data-gf-empty]')!.hidden).toBe(
			true,
		);
		expect(root.querySelectorAll('*').length).toBe(before);
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(true);
		off();
	});

	it('labels the axes and leaves a monitoring outage open', async () => {
		const off = bindGrafana(root);
		const fig = root.querySelector('[data-gf-chart="network"]')!;
		const axis = (a: string) => [...fig.querySelectorAll(`[data-gf-${a}]`)].map((e) => e.textContent);
		expect(axis('y')).toEqual(['', '', '', '', '']);
		set(gs.$state, 'authenticated');
		set(gs.$window, { start: 0, end: 3600, step: 60 });
		set(
			gs.$networkTimeSeries,
			[0, 60, 120, 3480, 3540, 3600].map((timestamp) => ({ timestamp, rx: 6_100_000, tx: 1000 })),
		);
		await flush();
		expect(axis('y')).toEqual(['8.0 MB/s', '6.0 MB/s', '4.0 MB/s', '2.0 MB/s', '0 B/s']);
		expect(axis('x').every(Boolean)).toBe(true);
		const d = fig.querySelector('[data-gf-series="rx"]')!.getAttribute('d')!;
		expect(d.match(/M/g)).toHaveLength(2);
		expect(d).toMatch(/^M0\.0 /);
		expect(d).toContain('L600.0 ');
		off();
	});

	it('withdraws the staff hint when Grafana refuses the account', async () => {
		const off = bindGrafana(root);
		set(gs.$state, 'forbidden');
		await flush();
		expect(root.dataset['gfView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(
			false,
		);
		off();
	});

	it('filters alerts in place', async () => {
		const off = bindGrafana(root);
		set(gs.$alerts, [
			{
				labels: { alertname: 'A', severity: 'critical' },
				annotations: {},
				state: 'firing',
				activeAt: null,
				value: null,
			},
			{
				labels: { alertname: 'B' },
				annotations: {},
				state: 'pending',
				activeAt: null,
				value: null,
			},
		]);
		set(gs.$alertsLoaded, true);
		await flush();
		expect(root.querySelectorAll('[data-gf-alerts] li').length).toBe(2);
		expect(root.querySelector('[data-gf-count="firing"]')!.textContent).toBe(
			'1',
		);
		root.querySelector<HTMLElement>('[data-gf-filter="firing"]')!.click();
		expect(root.querySelectorAll('[data-gf-alerts] li').length).toBe(1);
		expect(
			root
				.querySelector('[data-gf-filter="firing"]')!
				.getAttribute('aria-pressed'),
		).toBe('true');
		expect(
			root.querySelector<HTMLElement>('[data-gf-alerts-empty]')!.hidden,
		).toBe(true);
		off();
	});

	it('loads alerts once the user is known', async () => {
		fetchAlerts.mockResolvedValue({
			alerts: [],
			firingCount: 0,
			pendingCount: 0,
			fetchedAt: 0,
			fromCache: false,
		});
		const off = bindGrafana(root);
		set(gs.$accessToken, 't');
		set(gs.$userId, 'u');
		await flush();
		expect(fetchAlerts).toHaveBeenCalledWith('t', 'u', false);
		expect(gs.$alertsLoaded.get()).toBe(true);
		off();
	});

	it('says the fetch failed when alerts on screen could not be refreshed', async () => {
		const off = bindGrafana(root);
		set(gs.$state, 'authenticated');
		set(gs.$alerts, [
			{ labels: { alertname: 'A' }, annotations: {}, state: 'firing', activeAt: null, value: null },
		]);
		set(gs.$alertsLoaded, true);
		set(gs.$alertsError, 'Could not fetch alerts from Grafana');
		await flush();
		const label = root.querySelector<HTMLElement>('[data-gf-updated]')!;
		expect(label.textContent).toBe('Alerts failed');
		expect(label.title).toBe('Could not fetch alerts from Grafana');
		set(gs.$alertsError, null);
		off();
	});
});
