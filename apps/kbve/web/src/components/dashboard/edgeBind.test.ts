// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: vi.fn(),
	SUPABASE_URL: 'https://sb.test',
}));

import { $auth } from '@kbve/droid/state/auth';
import { bindEdge, pool, type EdgeDeps } from './edgeBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-edge data-ed-view="loading">
		<span data-ed-updated></span><button data-ed-refresh disabled></button>
		<div data-ed-tile="total"><span data-v></span></div>
		<div data-ed-tile="down"><span data-v></span></div>
		<ul data-ed-fns></ul><p data-ed-empty></p>
	</section>`;
	return document.querySelector('[data-edge]')!;
}

const manifest = {
	version: '0.1.55',
	functions: [
		{ name: 'health', label: 'Health', description: 'core' },
		{ name: 'meme', label: 'Meme', description: 'memes' },
	],
};

function deps(status: (url: string) => number): EdgeDeps {
	return {
		token: async () => 't',
		now: () => 0,
		fetch: (async (url: string) =>
			new Response(JSON.stringify(manifest), {
				status: status(String(url)),
			})) as typeof fetch,
	};
}

describe('bindEdge', () => {
	beforeEach(() => {
		localStorage.clear();
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('checks every function both ways and lists the failing one first', async () => {
		const root = page();
		const off = bindEdge(
			root,
			deps((u) => (u.includes('sb.test/functions/v1/meme') ? 503 : 200)),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		for (let i = 0; i < 6; i++) await flush();
		expect(root.dataset['edView']).toBe('ready');
		expect(
			root.querySelector('[data-ed-tile="total"] [data-v]')!.textContent,
		).toBe('2');
		const rows = root.querySelectorAll('[data-ed-fns] li');
		expect(rows.length).toBe(2);
		expect(rows[0].textContent).toContain('Meme');
		expect(rows[0].textContent).toContain('HTTP 503');
		off();
	});

	it('shows the staff gate when the proxy refuses', async () => {
		const root = page();
		const off = bindEdge(
			root,
			deps((u) => (u.includes('/dashboard/edge/proxy/') ? 403 : 200)),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		for (let i = 0; i < 4; i++) await flush();
		expect(root.dataset['edView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(
			false,
		);
		off();
	});
});

describe('pool', () => {
	it('keeps order and never runs more than the limit at once', async () => {
		let live = 0;
		let peak = 0;
		const out = await pool([1, 2, 3, 4, 5, 6, 7], 3, async (n) => {
			peak = Math.max(peak, ++live);
			await flush();
			live--;
			return n * 10;
		});
		expect(out).toEqual([10, 20, 30, 40, 50, 60, 70]);
		expect(peak).toBe(3);
	});
});
