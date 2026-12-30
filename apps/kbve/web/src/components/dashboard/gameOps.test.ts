// @vitest-environment jsdom
import { existsSync } from 'node:fs';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { atom } from 'nanostores';

vi.mock('@kbve/droid', async () => {
	const { atom } = await import('nanostores');
	return { $auth: atom({ tone: 'loading' }) };
});
vi.mock('./homeService', async () => {
	const { atom } = await import('nanostores');
	return {
		homeService: {
			$authState: atom('loading'),
			$isStaff: atom(false),
			$staffSettled: atom(false),
			initAuth: vi.fn().mockResolvedValue(undefined),
		},
	};
});

vi.mock('./sessionFetch', () => ({ sessionToken: async () => 't' }));
vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth as auth } from '@kbve/droid';
import { homeService } from './homeService';
import { bindGameOps, gameOpsView, TILES, type GameOpsDeps } from './gameOps';

const flush = async () => {
	for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
};

const deps = (over: Partial<GameOpsDeps> = {}): GameOpsDeps => ({
	token: async () => 't',
	fleet: async () => ({ pods: [], gone: [], players: { mc: 0, chuckrpg: 0, rareicon: 0 } }),
	now: () => Date.parse('2026-11-24T06:00:00Z'),
	...over,
});

describe('TILES', () => {
	it('link only to pages the dashboard has', () => {
		for (const t of TILES) {
			const path = t.href.replace(/\/$/, '');
			const doc = `${process.cwd()}/../../../docs${path}`;
			const page = `${process.cwd()}/src/pages${path}`;
			expect(
				[`${doc}/index.mdx`, `${doc}.mdx`, `${page}.astro`, `${page}/index.astro`].some(existsSync),
				t.href,
			).toBe(true);
		}
	});
});

describe('gameOpsView', () => {
	it('follows the auth gate before the staff flag', () => {
		expect(gameOpsView('loading', true, 'auth')).toBe('loading');
		expect(gameOpsView('unauthenticated', false, 'guest')).toBe(
			'unauthenticated',
		);
	});

	it('shows the tiles to staff and "checking" to a signed-in non-staff user', () => {
		expect(gameOpsView('authenticated', true, 'auth')).toBe('staff');
		expect(gameOpsView('authenticated', false, 'auth')).toBe('checking');
		expect(gameOpsView('authenticated', false, 'loading')).toBe('checking');
		expect(gameOpsView('authenticated', false, 'guest')).toBe('denied');
	});

	it('denies a signed-in user once the staff check has answered', () => {
		expect(gameOpsView('authenticated', false, 'auth', true)).toBe('denied');
		expect(gameOpsView('authenticated', true, 'auth', true)).toBe('staff');
	});
});

describe('bindGameOps', () => {
	let root: HTMLElement;
	const shown = () =>
		Array.from(root.querySelectorAll<HTMLElement>('[data-go-view]'))
			.filter((e) => !e.hidden)
			.map((e) => e.dataset['goView']);

	beforeEach(() => {
		document.body.innerHTML = `<div data-gameops>${[
			'loading',
			'unauthenticated',
			'checking',
			'denied',
			'staff',
		]
			.map((v) => `<div data-go-view="${v}"></div>`)
			.join('')}</div>`;
		root = document.body.firstElementChild as HTMLElement;
		(homeService.$authState as ReturnType<typeof atom>).set('loading');
		(homeService.$isStaff as ReturnType<typeof atom>).set(false);
	});

	it('shows exactly one state and initialises auth', () => {
		const off = bindGameOps(root, deps());
		expect(shown()).toEqual(['loading']);
		expect(homeService.initAuth).toHaveBeenCalled();
		off();
	});

	it('swaps to the tiles when the staff flag arrives', async () => {
		const off = bindGameOps(root, deps());
		(auth as ReturnType<typeof atom>).set({ tone: 'auth' });
		(homeService.$authState as ReturnType<typeof atom>).set('authenticated');
		await Promise.resolve();
		expect(shown()).toEqual(['checking']);
		(homeService.$isStaff as ReturnType<typeof atom>).set(true);
		await Promise.resolve();
		expect(shown()).toEqual(['staff']);
		off();
	});
});

describe('TILES', () => {
	it('keeps the consoles', () => {
		expect(TILES.map((t) => t.key)).toEqual(['rows', 'mc', 'vibeshine']);
	});
});

describe('the roster', () => {
	const page = () => {
		document.body.innerHTML = `<div data-gameops><div data-go-view="staff" hidden></div>
			<span data-go-updated></span><button data-go-refresh disabled></button>
			<span data-go-verdict></span><h2 data-go-verdict-title></h2><p data-go-verdict-text></p>
			<span data-go-stat="up"></span><span data-go-stat-note="up"></span>
			<p data-go-error hidden><span data-go-error-text></span><button data-go-retry></button></p>
			<table><tbody data-go-rows></tbody></table></div>`;
		return document.body.firstElementChild as HTMLElement;
	};
	const staff = () => {
		(auth as ReturnType<typeof atom>).set({ tone: 'auth' });
		(homeService.$authState as ReturnType<typeof atom>).set('authenticated');
		(homeService.$isStaff as ReturnType<typeof atom>).set(true);
	};
	beforeEach(() => {
		(homeService.$authState as ReturnType<typeof atom>).set('loading');
		(homeService.$isStaff as ReturnType<typeof atom>).set(false);
	});

	it('asks for nothing until the account is known to be staff', async () => {
		const fleet = vi.fn(deps().fleet);
		const off = bindGameOps(page(), deps({ fleet }));
		await flush();
		expect(fleet).not.toHaveBeenCalled();
		staff();
		await flush();
		expect(fleet).toHaveBeenCalledTimes(1);
		off();
	});

	it('names the process that is down', async () => {
		const root = page();
		const pod = (key: string, ready = true) => ({ key, ready, running: true, started: 1, restarts: 0, memory: 1024, cpu: 0.1 });
		const off = bindGameOps(
			root,
			deps({
				fleet: async () => ({
					pods: [
						pod('arc-runners/mc-velocity-1'),
						pod('arc-runners/mc-lobby-1', false),
						pod('arc-runners/mc-fabric-1'),
						pod('chuckrpg/psx-1'),
						pod('rows-chuckrpg-beta/rows-1'),
						pod('rareicon/rareicon-server-1'),
						pod('arpg/arpg-server-1'),
					],
					gone: [],
					players: { mc: 2, chuckrpg: null, rareicon: null },
				}),
			}),
		);
		staff();
		await flush();
		expect(root.querySelector('[data-go-verdict-title]')!.textContent).toBe('3 of 4 games are up');
		expect(root.querySelector('[data-go-verdict-text]')!.textContent).toBe('Minecraft: Lobby down.');
		expect(root.querySelector('[data-go-stat="up"]')!.textContent).toBe('3 of 4');
		const row = root.querySelector('[data-go-rows] tr')!;
		expect(row.textContent).toContain('Lobby down');
		expect(row.textContent).toContain('Partly up');
		off();
	});

	it('reads as unknown when the first answer never comes', async () => {
		const root = page();
		const off = bindGameOps(
			root,
			deps({
				fleet: async () => {
					throw new Error('Prometheus has no pod readings');
				},
			}),
		);
		staff();
		await flush();
		expect(root.querySelector('[data-go-verdict]')!.textContent).toBe('Unknown');
		expect(root.querySelector('[data-go-verdict-title]')!.textContent).toBe('The games could not be read');
		expect(root.querySelector('[data-go-stat="up"]')!.textContent).toBe('—');
		expect(root.querySelector('[data-go-rows] tr')!.textContent).toContain('Unknown');
		expect(root.querySelector('[data-go-error-text]')!.textContent).toContain('Prometheus has no pod readings');
		off();
	});

	it('keeps the last answer and says so when a later read fails', async () => {
		const root = page();
		let fail = false;
		const off = bindGameOps(
			root,
			deps({
				fleet: async () => {
					if (fail) throw new Error('HTTP 502');
					return { pods: [], gone: [], players: { mc: 0, chuckrpg: 0, rareicon: 0 } };
				},
			}),
		);
		staff();
		await flush();
		fail = true;
		root.querySelector<HTMLButtonElement>('[data-go-refresh]')!.click();
		await flush();
		expect(root.querySelector<HTMLElement>('[data-go-error]')!.hidden).toBe(false);
		expect(root.querySelector('[data-go-error-text]')!.textContent).toContain('HTTP 502');
		expect(root.querySelector('[data-go-error-text]')!.textContent).toContain('last answer');
		expect(root.querySelector('[data-go-verdict-title]')!.textContent).toBe('0 of 4 games are up');
		off();
	});
});
