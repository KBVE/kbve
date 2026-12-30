// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { bindMc, type McDeps } from './mcBind';

const flush = () => new Promise((r) => setTimeout(r, 0));
const NOW = 1_795_384_476_000;

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-mc data-mc-view="loading">
		<span data-mc-updated></span><button data-mc-refresh disabled></button>
		<span data-mc-status></span><h2 data-mc-aside-title></h2><p data-mc-aside-text></p>
		<span data-mc-stat="players"></span><span data-mc-stat="slots"></span>
		<span data-mc-stat="up"></span><span data-mc-stat="age"></span>
		<p data-mc-error hidden><span data-mc-error-text></span><button data-mc-retry></button></p>
		<ul data-mc-servers data-sk></ul><p data-mc-servers-empty hidden></p>
		<form data-mc-console>
			<button type="button" data-mc-action="broadcast" aria-pressed="true"></button>
			<button type="button" data-mc-action="teleport" aria-pressed="false"></button>
			<p data-mc-hint></p>
			<select name="server"><option value="lobby">Lobby</option><option value="survival">Survival</option></select>
			<div data-mc-for="broadcast"><input name="message" /></div>
			<div data-mc-for="teleport" hidden><input name="player" /><input name="target" /></div>
			<p data-mc-form-error hidden></p>
			<button type="submit" data-mc-run>Run</button>
			<button type="button" data-mc-clear hidden></button>
		</form>
		<ul data-mc-log></ul><p data-mc-log-empty></p>
	</div>`;
	return document.querySelector('[data-mc]')!;
}

const players = {
	online: 1,
	max: 50,
	players: [{ name: 'alice', uuid: 'u1', skin_url: null, server: 'survival', position: null }],
	servers: [
		{ server: 'lobby', online: 0, max: 0, reachable: true },
		{ server: 'survival', online: 1, max: 50, reachable: true },
	],
	cached_at: 1_795_384_466,
};

interface Call {
	url: string;
	init?: RequestInit;
}

function deps(calls: Call[], health = 200, exec: [number, unknown] = [200, { success: true, response: 'said' }]): McDeps {
	return {
		token: async () => 't',
		now: () => NOW,
		fetch: (async (url: string, init?: RequestInit) => {
			calls.push({ url: String(url), init });
			if (String(url).endsWith('/health')) return new Response('{}', { status: health });
			if (String(url).endsWith('/edge/proxy/mc')) return new Response(JSON.stringify(exec[1]), { status: exec[0] });
			return new Response(JSON.stringify(players), { status: 200 });
		}) as typeof fetch,
	};
}

async function signIn(id: string) {
	$auth.set({ ...$auth.get(), tone: 'auth', id });
	for (let i = 0; i < 8; i++) await flush();
}

describe('bindMc', () => {
	beforeEach(() => {
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('checks staff, then paints the servers without running anything', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, deps(calls), async () => {});
		await signIn('u1');
		expect(root.dataset['mcView']).toBe('ready');
		expect(calls.map((c) => c.url.replace(/^.*\/dashboard\//, '/dashboard/'))).toEqual(['/dashboard/edge/proxy/health', '/api/v1/mc/players']);
		expect(calls.some((c) => c.init?.method === 'POST')).toBe(false);
		expect(root.querySelector('[data-mc-stat="players"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-mc-stat="up"]')!.textContent).toBe('2 of 2');
		expect(root.querySelector('[data-mc-status]')!.textContent).toBe('Up');
		expect(root.querySelectorAll('[data-mc-servers] > li')).toHaveLength(2);
		expect(root.querySelector('[data-mc-servers]')!.textContent).toContain('alice');
		off();
	});

	it('shows the staff gate when the proxy refuses', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, deps(calls, 403), async () => {});
		await signIn('u2');
		expect(root.dataset['mcView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		expect(calls.map((c) => c.url.replace(/^.*\/dashboard\//, '/dashboard/'))).toEqual(['/dashboard/edge/proxy/health']);
		off();
	});

	it('leaves the loading gate and shows the public list when the session cannot be read', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, { ...deps(calls), token: async () => null }, async () => {});
		await signIn('u5');
		expect(root.dataset['mcView']).toBe('ready');
		expect(root.querySelectorAll('[data-mc-servers] > li')).toHaveLength(2);
		expect(calls.some((c) => c.url.endsWith('/health'))).toBe(false);
		off();
	});

	it('runs a broadcast only on submit, and logs the answer', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, deps(calls), async () => {});
		await signIn('u3');
		root.querySelector<HTMLInputElement>('[name="message"]')!.value = 'hello';
		expect(calls.filter((c) => c.url.endsWith('/mc'))).toHaveLength(0);
		root.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		for (let i = 0; i < 4; i++) await flush();
		const posts = calls.filter((c) => c.url.endsWith('/edge/proxy/mc'));
		expect(posts).toHaveLength(1);
		expect(posts[0].init?.method).toBe('POST');
		expect(JSON.parse(String(posts[0].init?.body))).toEqual({ command: 'admin.broadcast', server: 'lobby', message: 'hello' });
		const entry = root.querySelector('[data-mc-log] li')!;
		expect(entry.textContent).toContain('say hello');
		expect(entry.textContent).toContain('said');
		expect(root.querySelector<HTMLElement>('[data-mc-log-empty]')!.hidden).toBe(true);
		off();
	});

	it('stops a bad teleport before it leaves the page', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, deps(calls), async () => {});
		await signIn('u4');
		root.querySelector<HTMLButtonElement>('[data-mc-action="teleport"]')!.click();
		expect(root.querySelector<HTMLElement>('[data-mc-for="teleport"]')!.hidden).toBe(false);
		expect(root.querySelector<HTMLElement>('[data-mc-for="broadcast"]')!.hidden).toBe(true);
		root.querySelector<HTMLInputElement>('[name="player"]')!.value = '@a';
		root.querySelector<HTMLInputElement>('[name="target"]')!.value = 'Alex';
		root.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await flush();
		expect(calls.filter((c) => c.url.endsWith('/edge/proxy/mc'))).toHaveLength(0);
		expect(root.querySelector<HTMLElement>('[data-mc-form-error]')!.hidden).toBe(false);
		off();
	});

	it('logs a refusal from the function as a failed run', async () => {
		const root = page();
		const calls: Call[] = [];
		const off = bindMc(root, deps(calls, 200, [403, { error: 'Access denied: ADMIN or service_role required' }]), async () => {});
		await signIn('u5');
		root.querySelector<HTMLInputElement>('[name="message"]')!.value = 'hi';
		root.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		for (let i = 0; i < 4; i++) await flush();
		const entry = root.querySelector<HTMLElement>('[data-mc-log] li')!;
		expect(entry.dataset['ok']).toBe('false');
		expect(entry.textContent).toContain('ADMIN or service_role');
		off();
	});
});
