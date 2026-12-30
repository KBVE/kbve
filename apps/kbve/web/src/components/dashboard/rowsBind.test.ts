// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { HttpError, ROWS_CACHE, bindRows, type RowsDeps } from './rowsBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-rows data-rw-view="loading">
		<button data-rw-refresh disabled></button><span data-rw-updated></span>
		<div data-rw-health></div>
		<span data-rw-stat="servers"></span><span data-rw-stat-note="servers"></span>
		<span data-rw-stat="allocated"></span><span data-rw-stat-note="allocated"></span>
		<span data-rw-stat="ready"></span><span data-rw-stat-note="ready"></span>
		<span data-rw-stat="players"></span><span data-rw-stat-note="players"></span>
		<button data-rw-filter="all" aria-pressed="true"><span data-rw-count></span></button>
		<button data-rw-filter="ready" aria-pressed="false"><span data-rw-count></span></button>
		<p data-rw-error hidden><span data-rw-error-text></span><button data-rw-retry></button></p>
		<ul data-rw-servers data-sk></ul><p data-rw-servers-empty hidden></p>
		<ul data-rw-players data-sk></ul><p data-rw-players-empty hidden></p>
		<ul data-rw-events data-sk></ul><p data-rw-events-empty hidden></p>
	</div>`;
	return document.querySelector('[data-rows]')!;
}

const ANSWERS: Record<string, unknown> = {
	Health: { status: 'healthy', version: '0.9.0', checks: { postgres: { ok: true, latency_ms: 2 } } },
	FleetStatus: {
		fleet_name: 'rows-chuckrpg-beta',
		game_servers: [
			{ name: 'gs-a', state: 'Allocated', address: '1.2.3.4', port: 7777, age_seconds: 900 },
			{ name: 'gs-r', state: 'Ready', address: '1.2.3.5', port: 7778, age_seconds: 60 },
		],
	},
	ActivePlayers: { total: 1, players: [{ character_name: 'Chuck', zone_name: 'Hub', zone_instance_id: 3 }] },
	InstanceLog: {
		events: [
			{
				timestamp: '2026-11-22T10:00:00Z',
				event: 'allocate',
				zone_instance_id: 3,
				map_name: 'Hub',
				game_server: 'gs-a',
				trigger: 'login',
			},
		],
	},
};

const answer = (path: string) => {
	const key = Object.keys(ANSWERS).find((k) => path.includes(`/api/System/${k}`));
	if (!key) throw new Error(`unexpected ${path}`);
	return ANSWERS[key];
};

function deps(over: Partial<RowsDeps> = {}): RowsDeps {
	return {
		token: async () => 't',
		get: (async (path: string) => answer(path)) as RowsDeps['get'],
		...over,
	};
}

const signIn = async (id = 'u1') => {
	$auth.set({ ...$auth.get(), tone: 'auth', id });
	for (let i = 0; i < 4; i++) await flush();
};

describe('bindRows', () => {
	beforeEach(() => {
		localStorage.clear();
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('asks the chuckrpg proxy for the beta tenant and fills the board', async () => {
		const seen: string[] = [];
		const root = page();
		const off = bindRows(
			root,
			deps({
				get: (async (path: string) => {
					seen.push(path);
					return answer(path);
				}) as RowsDeps['get'],
			}),
			async () => {},
		);
		await signIn();
		expect(seen.sort()).toEqual([
			'/dashboard/chuckrpg/proxy/chuckrpg-beta/api/System/ActivePlayers',
			'/dashboard/chuckrpg/proxy/chuckrpg-beta/api/System/FleetStatus',
			'/dashboard/chuckrpg/proxy/chuckrpg-beta/api/System/Health',
			'/dashboard/chuckrpg/proxy/chuckrpg-beta/api/System/InstanceLog?limit=20',
		]);
		expect(root.dataset['rwView']).toBe('ready');
		expect(root.querySelector('[data-rw-stat="servers"]')!.textContent).toBe('2');
		expect(root.querySelector('[data-rw-stat="allocated"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-rw-stat="players"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-rw-health]')!.textContent).toContain('Healthy');
		const servers = root.querySelector('[data-rw-servers]')!;
		expect(servers.hasAttribute('data-sk')).toBe(false);
		expect(servers.querySelectorAll('li')).toHaveLength(2);
		expect(servers.querySelector('li')!.textContent).toContain('gs-a');
		expect(root.querySelector('[data-rw-players]')!.textContent).toContain('Chuck');
		expect(root.querySelector('[data-rw-events]')!.textContent).toContain('allocate');
		expect(root.querySelector('[data-rw-updated]')!.textContent).toMatch(/^Updated /);
		expect(JSON.parse(localStorage.getItem(ROWS_CACHE)!).user_id).toBe('u1');
		off();
	});

	it('filters servers by state', async () => {
		const root = page();
		const off = bindRows(root, deps(), async () => {});
		await signIn();
		root.querySelector<HTMLButtonElement>('[data-rw-filter="ready"]')!.click();
		const servers = root.querySelector('[data-rw-servers]')!;
		expect(servers.querySelectorAll('li')).toHaveLength(1);
		expect(servers.textContent).toContain('gs-r');
		expect(root.querySelector('[data-rw-filter="ready"]')!.getAttribute('aria-pressed')).toBe('true');
		expect(root.querySelector('[data-rw-filter="ready"] [data-rw-count]')!.textContent).toBe('1');
		off();
	});

	it('keeps the other boards when one call fails', async () => {
		const root = page();
		const off = bindRows(
			root,
			deps({
				get: (async (path: string) => {
					if (path.includes('FleetStatus')) throw new HttpError(502);
					return answer(path);
				}) as RowsDeps['get'],
			}),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-rw-players]')!.textContent).toContain('Chuck');
		const empty = root.querySelector<HTMLElement>('[data-rw-servers-empty]')!;
		expect(empty.hidden).toBe(false);
		expect(empty.textContent).toContain('ROWS backend unreachable');
		expect(root.querySelector<HTMLElement>('[data-rw-error]')!.hidden).toBe(true);
		off();
	});

	it('shows the banner when nothing answers', async () => {
		const root = page();
		const off = bindRows(
			root,
			deps({
				get: (async () => {
					throw new HttpError(503);
				}) as RowsDeps['get'],
			}),
			async () => {},
		);
		await signIn();
		expect(root.querySelector<HTMLElement>('[data-rw-error]')!.hidden).toBe(false);
		expect(root.querySelector('[data-rw-error-text]')!.textContent).toContain('ROWS proxy not configured');
		expect(root.querySelector('[data-rw-updated]')!.textContent).toBe('Fetch failed');
		off();
	});

	it('shows the staff gate and drops the hint on a 403', async () => {
		const root = page();
		const off = bindRows(
			root,
			deps({
				get: (async () => {
					throw new HttpError(403);
				}) as RowsDeps['get'],
			}),
			async () => {},
		);
		await signIn('u2');
		expect(root.dataset['rwView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		off();
	});

	it('paints a cached snapshot before the fetch answers', async () => {
		localStorage.setItem(
			ROWS_CACHE,
			JSON.stringify({
				user_id: 'u1',
				tenant: 'chuckrpg-beta',
				at: 1,
				health: null,
				fleet: ANSWERS['FleetStatus'],
				players: null,
				events: null,
			}),
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		const root = page();
		const off = bindRows(root, deps({ get: () => new Promise(() => {}) }), async () => {});
		expect(root.querySelectorAll('[data-rw-servers] li')).toHaveLength(2);
		expect(root.querySelector('[data-rw-updated]')!.textContent).toBe('Cached');
		off();
	});

	it('gates a guest without asking the proxy', async () => {
		const get = vi.fn();
		const root = page();
		const off = bindRows(root, deps({ get: get as unknown as RowsDeps['get'] }), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['rwView']).toBe('unauthenticated');
		expect(get).not.toHaveBeenCalled();
		off();
	});

	it('stops calling ROWS healthy once its health check fails, and names what is old', async () => {
		let down = false;
		const root = page();
		const off = bindRows(
			root,
			deps({
				get: (async (path: string) => {
					if (down && path.includes('/Health')) throw new HttpError(504);
					return answer(path);
				}) as RowsDeps['get'],
			}),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-rw-health]')!.textContent).toContain('Healthy');
		down = true;
		root.querySelector<HTMLButtonElement>('[data-rw-refresh]')!.click();
		await flush();
		await flush();
		expect(root.querySelector('[data-rw-health]')!.textContent).toBe('Health check did not answer: ROWS timed out.');
		expect(root.querySelector('[data-rw-updated]')!.textContent).toMatch(/^Updated .+ except health$/);
		off();
	});

	it('dates the saved copy when nothing answers, and claims none when there is none', async () => {
		const get = (async () => {
			throw new HttpError(502);
		}) as RowsDeps['get'];
		const bare = page();
		const offBare = bindRows(bare, deps({ get }), async () => {});
		await signIn();
		expect(bare.querySelector('[data-rw-error-text]')!.textContent).toBe(
			'ROWS did not answer (ROWS backend unreachable).',
		);
		offBare();

		const at = Date.now() - 3 * 3_600_000;
		localStorage.setItem(
			ROWS_CACHE,
			JSON.stringify({
				user_id: 'u1',
				tenant: 'chuckrpg-beta',
				at,
				health: ANSWERS['Health'],
				fleet: ANSWERS['FleetStatus'],
				players: null,
				events: null,
			}),
		);
		const root = page();
		const off = bindRows(root, deps({ get }), async () => {});
		await signIn();
		expect(root.querySelector('[data-rw-error-text]')!.textContent).toContain('Showing the copy saved 3h 0m ago.');
		expect(root.querySelector('[data-rw-health]')!.textContent).not.toContain('Healthy');
		off();
	});
});
