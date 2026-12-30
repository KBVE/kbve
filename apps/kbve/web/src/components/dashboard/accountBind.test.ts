// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { bindAccount, type AccountDeps } from './accountBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-account data-ac-view="loading">
		<img data-ac-avatar-img hidden /><span data-ac-initial></span>
		<span data-ac-username></span><span data-ac-staff hidden></span>
		<p data-ac-email></p>
		<li data-ac-provider="github" data-on="false"></li>
		<a data-ac-public href="/"></a>
		<span data-ac-balance="credits"></span><span data-ac-balance="khash"></span>
		<path data-ac-spark="credits"></path><path data-ac-spark="khash"></path>
		<button data-ac-tab="recent" aria-selected="true"></button><button data-ac-tab="credits" aria-selected="false"></button>
		<div data-ac-panel="recent"><ul data-ac-ledger></ul><p data-ac-ledger-empty></p></div>
		<div data-ac-panel="chart" hidden><div data-ac-chart></div></div>
		<ul data-ac-forum="threads"></ul><p data-ac-forum-empty="threads"></p>
		<ul data-ac-forum="replies"></ul><p data-ac-forum-empty="replies"></p>
		<dd data-ac-device="Browser"></dd><dd data-ac-device="Network"></dd>
		<li data-ac-cap="ls" data-on="unknown"></li>
		<span data-ac-storage-bar></span><p data-ac-storage></p>
		<button data-ac-clear>Clear local data</button>
	</section>`;
	return document.querySelector('[data-account]')!;
}

function deps(over: Partial<AccountDeps> = {}): AccountDeps {
	return {
		token: async () => 't',
		get: (async (path: string) =>
			path.includes('balance')
				? { account_id: 'a1', credits: 1200, khash: 3, updated_at: '2026-11-02T00:00:00Z' }
				: {
						rows: [
							{
								ledger_id: 2,
								currency: 'credits',
								delta: 200,
								balance_after: 1200,
								source_kind: 'reward',
								reason: null,
								ref_type: null,
								ref_id: null,
								created_at: '2026-11-02T00:00:00Z',
							},
							{
								ledger_id: 1,
								currency: 'credits',
								delta: 1000,
								balance_after: 1000,
								source_kind: 'coupon',
								reason: null,
								ref_type: null,
								ref_id: null,
								created_at: '2026-11-01T00:00:00Z',
							},
						],
						next_cursor: null,
					}) as AccountDeps['get'],
		forum: async () => ({
			threads: [
				{
					id: 't1',
					title: 'Hello',
					slug: 'hello',
					status: 'active',
					comment_count: 2,
					last_activity_at: '2026-11-02T00:00:00Z',
					space: { slug: 'general', name: 'General' },
				},
			],
			replies: [],
		}),
		chart: vi.fn(async () => ({ mountBalanceChart: vi.fn(() => () => {}) })) as never,
		clear: vi.fn(async () => {}),
		nav: () => ({ userAgent: 'x Chrome/142.0', onLine: true }) as Navigator,
		...over,
	};
}

describe('bindAccount', () => {
	beforeEach(() => {
		localStorage.clear();
		document.documentElement.setAttribute('data-session-hint', '');
		$auth.set({
			...$auth.get(),
			tone: 'loading',
			id: '',
			username: undefined,
			flags: 0,
		});
	});

	it('fills profile, wallet and device once signed in', async () => {
		localStorage.setItem(
			'cache:profile:me',
			JSON.stringify({
				user_id: 'u1',
				cached_at: 0,
				profile: { email: 'a@b.c', connected_providers: ['github'] },
			}),
		);
		const root = page();
		const off = bindAccount(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1', username: 'alice' });
		for (let i = 0; i < 4; i++) await flush();
		expect(root.dataset['acView']).toBe('ready');
		expect(root.querySelector('[data-ac-username]')!.textContent).toBe(
			'@alice',
		);
		expect(root.querySelector('[data-ac-email]')!.textContent).toBe('a@b.c');
		expect(
			root.querySelector<HTMLElement>('[data-ac-provider="github"]')!.dataset[
				'on'
			],
		).toBe('true');
		expect(
			root
				.querySelector<HTMLAnchorElement>('[data-ac-public]')!
				.getAttribute('href'),
		).toBe('/@alice');
		expect(root.querySelector('[data-ac-balance="credits"]')!.textContent).toBe(
			(1200).toLocaleString(),
		);
		expect(root.querySelectorAll('[data-ac-ledger] li').length).toBe(2);
		expect(
			root.querySelector('[data-ac-spark="credits"]')!.getAttribute('d'),
		).toMatch(/^M/);
		expect(root.querySelector('[data-ac-device="Browser"]')!.textContent).toBe(
			'Chrome 142',
		);
		off();
	});

	it('lists the member\'s threads, from cache before the network answers', async () => {
		localStorage.setItem(
			'cache:account:forum',
			JSON.stringify({
				user_id: 'u1',
				threads: [
					{
						id: 'old',
						title: 'Cached',
						slug: null,
						status: 'draft',
						comment_count: 0,
						last_activity_at: '2026-10-01T00:00:00Z',
					},
				],
				replies: [],
			}),
		);
		let answer: () => void = () => {};
		const held = new Promise<void>((r) => (answer = r));
		const root = page();
		const off = bindAccount(
			root,
			deps({
				forum: async () => {
					await held;
					return deps().forum('u1', 't');
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1', username: 'alice' });
		await flush();
		const link = () =>
			root.querySelector<HTMLAnchorElement>('[data-ac-forum="threads"] a');
		expect(link()!.getAttribute('href')).toBe('/forum/t/old');
		answer();
		for (let i = 0; i < 4; i++) await flush();
		expect(link()!.getAttribute('href')).toBe('/forum/t/t1/hello');
		expect(
			root.querySelector<HTMLElement>('[data-ac-forum-empty="replies"]')!
				.hidden,
		).toBe(false);
		expect(
			JSON.parse(localStorage.getItem('cache:account:forum')!).threads[0].id,
		).toBe('t1');
		off();
	});

	it('takes two presses to clear local data', async () => {
		const d = deps();
		const root = page();
		const off = bindAccount(root, d, async () => {});
		const assign = vi.fn();
		Object.defineProperty(window, 'location', {
			value: { assign },
			configurable: true,
		});
		const btn = root.querySelector<HTMLButtonElement>('[data-ac-clear]')!;
		btn.click();
		expect(d.clear).not.toHaveBeenCalled();
		btn.click();
		await flush();
		expect(d.clear).toHaveBeenCalledOnce();
		expect(assign).toHaveBeenCalledWith('/');
		off();
	});

	it('loads the chart only when a chart tab opens', async () => {
		const mount = vi.fn(() => () => {});
		const chart = vi.fn(async () => ({ mountBalanceChart: mount }));
		const root = page();
		const off = bindAccount(root, deps({ chart: chart as never }), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1', username: 'alice' });
		for (let i = 0; i < 4; i++) await flush();
		expect(chart).not.toHaveBeenCalled();
		root.querySelector<HTMLButtonElement>('[data-ac-tab="credits"]')!.click();
		for (let i = 0; i < 2; i++) await flush();
		expect(chart).toHaveBeenCalledOnce();
		expect(mount).toHaveBeenCalledWith(
			root.querySelector('[data-ac-chart]'),
			expect.arrayContaining([expect.objectContaining({ ledger_id: 2 })]),
			'credits',
		);
		expect(root.querySelector<HTMLElement>('[data-ac-panel="recent"]')!.hidden).toBe(true);
		expect(root.querySelector<HTMLElement>('[data-ac-panel="chart"]')!.hidden).toBe(false);
		root.querySelector<HTMLButtonElement>('[data-ac-tab="recent"]')!.click();
		expect(root.querySelector<HTMLElement>('[data-ac-panel="chart"]')!.hidden).toBe(true);
		off();
	});

	it('shows the sign-in gate for a guest and drops the hint', async () => {
		const root = page();
		const off = bindAccount(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['acView']).toBe('unauthenticated');
		expect(document.documentElement.hasAttribute('data-session-hint')).toBe(
			false,
		);
		off();
	});
});
