// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { FORGEJO_CACHE, HttpError, bindForgejo, type ForgejoDeps } from './forgejoBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-forgejo data-fj-view="loading">
		<div data-fj-latest></div>
		<span data-fj-stat="repos"></span><span data-fj-stat-note="repos"></span>
		<span data-fj-stat="pulls"></span><span data-fj-stat-note="pulls"></span>
		<span data-fj-stat="issues"></span><span data-fj-stat-note="issues"></span>
		<span data-fj-stat="storage"></span><span data-fj-stat-note="storage"></span>
		<span data-fj-updated></span><button data-fj-refresh disabled></button>
		<input data-fj-search />
		<button data-fj-filter="all" aria-pressed="true"><span data-fj-count></span></button>
		<button data-fj-filter="private" aria-pressed="false"><span data-fj-count></span></button>
		<p data-fj-error hidden><span data-fj-error-text></span><button data-fj-retry></button></p>
		<ul data-fj-repos data-sk></ul><p data-fj-empty hidden></p><p data-fj-more hidden></p>
		<ul data-fj-storage data-sk></ul><p data-fj-storage-empty hidden></p>
	</div>`;
	return document.querySelector('[data-forgejo]')!;
}

const raw = (full_name: string, over: Record<string, unknown> = {}) => ({
	full_name,
	size: 1024,
	default_branch: 'main',
	updated_at: '2026-11-20T00:00:00Z',
	open_issues_count: 1,
	open_pr_counter: 2,
	html_url: `https://git.kbve.com/${full_name}`,
	...over,
});

function deps(over: Partial<ForgejoDeps> = {}): ForgejoDeps {
	return {
		token: async () => 't',
		page: async () => ({
			repos: [raw('kbve/workspace', { updated_at: '2026-11-21T00:00:00Z' }), raw('kbve/secret', { private: true })],
			total: '2',
		}),
		...over,
	};
}

const signIn = async (id = 'u1') => {
	$auth.set({ ...$auth.get(), tone: 'auth', id });
	for (let i = 0; i < 4; i++) await flush();
};

describe('bindForgejo', () => {
	beforeEach(() => {
		localStorage.clear();
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('fills the stats, the newest pushes and the lists, then caches', async () => {
		const root = page();
		const off = bindForgejo(root, deps(), async () => {});
		await signIn();
		expect(root.dataset['fjView']).toBe('ready');
		expect(root.querySelector('[data-fj-stat="repos"]')!.textContent).toBe('2');
		expect(root.querySelector('[data-fj-stat-note="repos"]')!.textContent).toBe('1 private');
		expect(root.querySelector('[data-fj-stat="pulls"]')!.textContent).toBe('4');
		expect(root.querySelector('[data-fj-stat="storage"]')!.textContent).toBe('2 MB');
		expect(root.querySelector('[data-fj-latest] li')!.textContent).toContain('kbve/workspace');
		const list = root.querySelector('[data-fj-repos]')!;
		expect(list.hasAttribute('data-sk')).toBe(false);
		expect(list.querySelectorAll('li').length).toBe(2);
		expect(root.querySelectorAll('[data-fj-storage] li').length).toBe(2);
		expect(root.querySelector<HTMLButtonElement>('[data-fj-refresh]')!.disabled).toBe(false);
		expect(JSON.parse(localStorage.getItem(FORGEJO_CACHE)!).user_id).toBe('u1');
		off();
	});

	it('filters and searches the list', async () => {
		const root = page();
		const off = bindForgejo(root, deps(), async () => {});
		await signIn();
		root.querySelector<HTMLButtonElement>('[data-fj-filter="private"]')!.click();
		const list = root.querySelector('[data-fj-repos]')!;
		expect(list.querySelectorAll('li').length).toBe(1);
		expect(root.querySelector('[data-fj-filter="private"]')!.getAttribute('aria-pressed')).toBe('true');
		const input = root.querySelector<HTMLInputElement>('[data-fj-search]')!;
		input.value = 'nothing-like-it';
		input.dispatchEvent(new Event('input', { bubbles: true }));
		expect(root.querySelector<HTMLElement>('[data-fj-empty]')!.hidden).toBe(false);
		expect(root.querySelector('[data-fj-empty]')!.textContent).toBe('No repositories match.');
		off();
	});

	it('walks every full page and counts exactly without X-Total-Count', async () => {
		const pages: number[] = [];
		const full = Array.from({ length: 50 }, (_, i) => raw(`kbve/r${i}`));
		const root = page();
		const off = bindForgejo(
			root,
			deps({
				page: async (_t, p) => {
					pages.push(p);
					return { repos: p === 1 ? full : [raw('kbve/last')], total: null };
				},
			}),
			async () => {},
		);
		await signIn();
		for (let i = 0; i < 4; i++) await flush();
		expect(pages).toEqual([1, 2]);
		expect(root.querySelector('[data-fj-stat="repos"]')!.textContent).toBe('51');
		expect(root.querySelector<HTMLElement>('[data-fj-more]')!.hidden).toBe(true);
		off();
	});

	it('keeps the saved copy and says so when Forgejo fails', async () => {
		localStorage.setItem(
			FORGEJO_CACHE,
			JSON.stringify({
				user_id: 'u1',
				at: Date.now() - 3 * 3_600_000,
				total: 1,
				exact: true,
				repos: [{ full: 'kbve/cached', desc: '', private: false, mirror: false, archived: false, sizeKb: 1, branch: 'main', updated: '', issues: 0, pulls: 0, url: '', language: '' }],
			}),
		);
		const root = page();
		const off = bindForgejo(
			root,
			deps({ page: async () => { throw new HttpError(502); } }),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-fj-repos]')!.textContent).toContain('kbve/cached');
		expect(root.querySelector<HTMLElement>('[data-fj-error]')!.hidden).toBe(false);
		expect(root.querySelector('[data-fj-updated]')!.textContent).toBe('Could not refresh');
		expect(root.querySelector('[data-fj-error-text]')!.textContent).toBe('Showing the copy from 3 h ago; http 502.');
		off();
	});

	it('says how old the saved copy is while the refresh runs', async () => {
		localStorage.setItem(
			FORGEJO_CACHE,
			JSON.stringify({ user_id: 'u1', at: Date.now() - 2 * 86_400_000, total: 0, exact: true, repos: [] }),
		);
		const root = page();
		const off = bindForgejo(root, deps({ page: () => new Promise(() => {}) }), async () => {});
		await signIn();
		expect(root.querySelector('[data-fj-updated]')!.textContent).toBe('Saved copy, 2 d ago');
		off();
	});

	it('shows the staff gate and drops the hint on a 403', async () => {
		const root = page();
		const off = bindForgejo(root, deps({ page: async () => { throw new HttpError(403); } }), async () => {});
		await signIn('u2');
		expect(root.dataset['fjView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		off();
	});

	it('gates a guest', async () => {
		const root = page();
		const off = bindForgejo(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['fjView']).toBe('unauthenticated');
		off();
	});
});
