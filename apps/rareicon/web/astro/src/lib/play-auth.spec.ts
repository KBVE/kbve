import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthBridge } from '@kbve/astro/auth/AuthBridge';

const KEY = 'sb-x-auth-token';
const bridge = new AuthBridge('https://x.test', 'anon');
vi.doMock('@/lib/supa', () => ({ authBridge: bridge }));

// Carries the username claim, so the page has no claim of its own to make first.
const jwt = `h.${btoa(JSON.stringify({ sub: 'u1', kbve_username: 'ada' }))}.s`;
const session = JSON.stringify({
	access_token: jwt,
	refresh_token: 'r',
	token_type: 'bearer',
	expires_in: 3600,
	expires_at: Math.floor(Date.now() / 1000) + 3600,
	user: { id: 'u1' },
});

describe('signing out on /play', () => {
	beforeEach(async () => {
		vi.resetModules();
		document.body.innerHTML = '<div id="signin-panel"></div>';
		localStorage.setItem('sb-auth-token', session);
		await bridge['storage'].setItem(KEY, session);
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
		localStorage.clear();
	});

	for (const [how, network] of [
		['rejects', () => Promise.reject(new TypeError('Failed to fetch'))],
		['hangs', () => new Promise(() => {})],
	] as const) {
		it(`leaves a guest with no session when the network call ${how}`, async () => {
			const fetched = vi.fn(network);
			vi.stubGlobal('fetch', fetched);
			vi.useFakeTimers();
			await import('./play-auth');
			await vi.advanceTimersByTimeAsync(100);
			expect(document.querySelector('.whoami')?.textContent).toContain('ada');
			document.querySelector<HTMLButtonElement>('.signout')?.click();
			await vi.advanceTimersByTimeAsync(6_000);
			expect(fetched).toHaveBeenCalled();
			expect(document.querySelector('.whoami')).toBeNull();
			expect(document.querySelector('.picks')).not.toBeNull();
			expect(await bridge['storage'].getItem(KEY)).toBeNull();
			expect(localStorage.getItem('sb-auth-token')).toBeNull();
			expect(await window.rareiconToken?.()).toBeNull();
		});
	}
});
