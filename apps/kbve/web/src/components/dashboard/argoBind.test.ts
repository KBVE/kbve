// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));
vi.mock('@/lib/idb-cache', () => ({
	cacheGet: vi.fn(async () => null),
	cacheSet: vi.fn(async () => {}),
	cacheDel: vi.fn(async () => {}),
}));

import { $auth } from '@kbve/droid/state/auth';
import { argoService } from './argoService';
import { bindArgo, type ArgoDeps } from './argoBind';

const flush = () => new Promise((r) => setTimeout(r, 0));
const quiet: ArgoDeps = { health: async () => null, logs: async () => [] };

const rawApp = (name: string, health: string, sync: string) => ({
	metadata: { name, namespace: 'argocd', creationTimestamp: '' },
	spec: {
		project: 'default',
		destination: { server: '', namespace: 'kbve' },
		source: { repoURL: 'r', path: 'p', targetRevision: 'main' },
	},
	status: {
		sync: { status: sync, revision: 'abcdef1' },
		health: { status: health },
		history: [
			{ id: 1, revision: 'aaaaaaa' },
			{ id: 2, revision: 'bbbbbbb' },
		],
	},
});

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-argo data-ar-view="loading">
		<span data-ar-updated></span><button data-ar-refresh disabled></button>
		<div data-ar-tile="total"><span data-v></span></div>
		<input data-ar-search />
		<button data-ar-filter="all"><span data-ar-count></span></button>
		<button data-ar-filter="degraded"><span data-ar-count></span></button>
		<ul data-ar-apps></ul><p data-ar-apps-empty></p>
		<aside data-ar-drawer hidden>
			<h2 data-ar-drawer-title></h2><p data-ar-drawer-sub></p>
			<button data-ar-close></button>
			<button data-ar-action="sync"></button><span data-ar-action-msg></span>
			<button data-ar-tab="summary"></button><button data-ar-tab="history"></button>
			<div data-ar-pane></div>
		</aside>
	</section>`;
	return document.querySelector('[data-argo]')!;
}

describe('bindArgo', () => {
	beforeEach(() => {
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.setKey('tone', 'loading');
		$auth.setKey('id', '');
		argoService.$applications.set([]);
		argoService.$lastUpdated.set(null);
		argoService.$expandedApp.set(null);
		argoService.$cardFilter.set('all');
		argoService.$authState.set('loading');
		globalThis.fetch = vi.fn(
			async () =>
				new Response(
					JSON.stringify({
						items: [
							rawApp('web', 'Healthy', 'Synced'),
							rawApp('db', 'Degraded', 'OutOfSync'),
						],
					}),
					{ status: 200 },
				),
		) as typeof fetch;
	});

	it('asks again for a first token that could not be read', async () => {
		const root = page();
		let t: string | null = null;
		const off = bindArgo(
			root,
			async () => {},
			async () => t,
			quiet,
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u9' });
		for (let i = 0; i < 5; i++) await flush();
		expect(root.querySelectorAll('[data-ar-app]')).toHaveLength(0);
		t = 't';
		root.querySelector<HTMLButtonElement>('[data-ar-refresh]')!.click();
		for (let i = 0; i < 5; i++) await flush();
		expect(root.querySelectorAll('[data-ar-app]')).toHaveLength(2);
		off();
	});

	it('stops polling once refused and when unbound', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
		const root = page();
		const off = bindArgo(
			root,
			async () => {},
			async () => 't',
			quiet,
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u8' });
		for (let i = 0; i < 5; i++) await flush();
		const before = vi.mocked(fetch).mock.calls.length;
		const settle = () => new Promise((r) => setTimeout(r, 700));
		argoService.$authState.set('forbidden');
		vi.advanceTimersByTime(60_000);
		await settle();
		expect(vi.mocked(fetch).mock.calls.length).toBe(before);
		argoService.$authState.set('authenticated');
		vi.advanceTimersByTime(30_000);
		await settle();
		expect(vi.mocked(fetch).mock.calls.length).toBeGreaterThan(before);
		const then = vi.mocked(fetch).mock.calls.length;
		off();
		vi.advanceTimersByTime(60_000);
		await settle();
		expect(vi.mocked(fetch).mock.calls.length).toBe(then);
		vi.useRealTimers();
	});

	it('lists apps once auth settles and opens a drawer on click', async () => {
		const root = page();
		const off = bindArgo(
			root,
			async () => {},
			async () => 't',
			quiet,
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		for (let i = 0; i < 5; i++) await flush();
		expect(root.dataset['arView']).toBe('ready');
		const rows = root.querySelectorAll<HTMLElement>('[data-ar-app]');
		expect([...rows].map((r) => r.dataset['arApp'])).toEqual(['db', 'web']);
		expect(
			root.querySelector('[data-ar-tile="total"] [data-v]')!.textContent,
		).toBe('2');

		rows[0].click();
		await flush();
		const drawer = document.querySelector<HTMLElement>('[data-ar-drawer]')!;
		expect(drawer.hidden).toBe(false);
		expect(document.querySelector('[data-ar-drawer-title]')!.textContent).toBe(
			'db',
		);

		document.querySelector<HTMLElement>('[data-ar-tab="history"]')!.click();
		await flush();
		const rb = document.querySelector<HTMLButtonElement>('[data-ar-rollback="1"]')!;
		const rollback = vi.spyOn(argoService, 'rollbackApp').mockResolvedValue();
		rb.click();
		expect(rollback).not.toHaveBeenCalled();
		expect(rb.textContent).toContain('Confirm');
		rb.click();
		expect(rollback).toHaveBeenCalledWith('db', 1);

		document.querySelector<HTMLElement>('[data-ar-close]')!.click();
		await flush();
		expect(drawer.hidden).toBe(true);
		off();
	});

	it('opens the history of an app built from several sources', async () => {
		const multi = rawApp('cilium', 'Healthy', 'Synced');
		multi.status.history = [{ id: 69, revisions: ['1.20.4', 'e69aa2abeaad7bff'] }] as never;
		globalThis.fetch = vi.fn(async () => new Response(JSON.stringify({ items: [multi] }), { status: 200 })) as typeof fetch;
		const root = page();
		const off = bindArgo(root, async () => {}, async () => 't', quiet);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u3' });
		for (let i = 0; i < 5; i++) await flush();
		root.querySelector<HTMLElement>('[data-ar-app="cilium"]')!.click();
		await flush();
		document.querySelector<HTMLElement>('[data-ar-tab="history"]')!.click();
		await flush();
		expect(document.querySelector('[data-ar-pane]')!.textContent).toContain('#69');
		off();
	});

	it('shows an auto-synced app its history without a rollback', async () => {
		const auto = rawApp('web', 'Healthy', 'Synced');
		Object.assign(auto.spec, { syncPolicy: { automated: { selfHeal: true } } });
		globalThis.fetch = vi.fn(async () => new Response(JSON.stringify({ items: [auto] }), { status: 200 })) as typeof fetch;
		const root = page();
		const off = bindArgo(root, async () => {}, async () => 't', quiet);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u5' });
		for (let i = 0; i < 5; i++) await flush();
		root.querySelector<HTMLElement>('[data-ar-app="web"]')!.click();
		await flush();
		document.querySelector<HTMLElement>('[data-ar-tab="history"]')!.click();
		await flush();
		const pane = document.querySelector('[data-ar-pane]')!;
		expect(pane.textContent).toContain('#1');
		expect(pane.textContent).toContain('Auto-sync is on');
		expect(pane.querySelector('[data-ar-rollback]')).toBeNull();
		off();
	});

	it('says how old the list is once a refresh fails', async () => {
		const root = page();
		const off = bindArgo(root, async () => {}, async () => 't', quiet);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u4' });
		for (let i = 0; i < 5; i++) await flush();
		argoService.$lastUpdated.set(new Date(Date.now() - 20 * 60_000));
		argoService.$error.set('ArgoCD API error: 500');
		await flush();
		expect(root.querySelector('[data-ar-updated]')!.textContent).toBe('Fetch failed, from 20m ago');
		off();
		argoService.$error.set(null);
	});

	it('reads the cluster header and the app namespace logs', async () => {
		const root = page();
		root.insertAdjacentHTML(
			'afterbegin',
			'<div data-ar-health><div data-ar-health-tile="cpu"><span data-v></span></div></div>',
		);
		document.querySelector('[data-ar-pane]')!.insertAdjacentHTML('beforebegin', '<button data-ar-tab="logs"></button>');
		const logs = vi.fn<ArgoDeps['logs']>(async () => [
			{ timestamp: '2026-11-20 11:59:00', level: 'error', message: 'boom', pod_namespace: 'kbve', pod_name: 'db-0', service: 'db', metadata: '' },
		]);
		const off = bindArgo(
			root,
			async () => {},
			async () => 't',
			{ health: async () => ({ nodes: 1, namespaces: 2, cpu: 90, memory: 10, disk: 10, podsRunning: 5, podsPending: 0, podsFailed: 0, restarts: 0 }), logs },
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		for (let i = 0; i < 5; i++) await flush();
		const cpu = root.querySelector<HTMLElement>('[data-ar-health-tile="cpu"]')!;
		expect(cpu.textContent).toBe('90%');
		expect(cpu.dataset['tone']).toBe('crit');

		root.querySelector<HTMLElement>('[data-ar-app="db"]')!.click();
		await flush();
		document.querySelector<HTMLElement>('[data-ar-tab="logs"]')!.click();
		for (let i = 0; i < 3; i++) await flush();
		expect(logs).toHaveBeenCalledWith('t', { namespace: 'kbve', minutes: 60, limit: 100 });
		const pane = document.querySelector('[data-ar-pane]')!;
		expect(pane.textContent).toContain('boom');
		expect(pane.querySelector('a[href^="/dashboard/clickhouse/"]')).not.toBeNull();
		off();
	});

	it('shows the sign-in gate for a guest and drops the hint', async () => {
		const root = page();
		const off = bindArgo(
			root,
			async () => {},
			async () => null,
			quiet,
		);
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['arView']).toBe('unauthenticated');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(
			false,
		);
		off();
	});
});
