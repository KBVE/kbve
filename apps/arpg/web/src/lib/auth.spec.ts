// @vitest-environment jsdom
import { SIGN_OUT_DEADLINE_MS } from '@kbve/astro/auth/deadline';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const KEY = 'sb-x-auth-token';

const idb = vi.hoisted(() => new Map<string, string>());
vi.mock('@kbve/astro/auth/IDBStorage', () => ({
	IDBStorage: class {
		async getItem(key: string) {
			return idb.get(key) ?? null;
		}
		async setItem(key: string, value: string) {
			idb.set(key, value);
		}
		async removeItem(key: string) {
			idb.delete(key);
		}
		async clearAll() {
			idb.clear();
		}
		close() {}
	},
}));

const session = (over: Record<string, unknown> = {}) =>
	JSON.stringify({
		access_token: 'old',
		refresh_token: 'r',
		token_type: 'bearer',
		expires_in: 3600,
		expires_at: Math.floor(Date.now() / 1000) + 3600,
		user: { id: 'u1' },
		...over,
	});

async function bridgeAt(url: string) {
	const { setSupabaseUrl } = await import('./supa');
	setSupabaseUrl(url);
	return (await import('./auth')).authBridge;
}

const fetched = vi.fn();

beforeEach(() => {
	vi.resetModules();
	vi.useFakeTimers();
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	fetched.mockReset();
	vi.stubGlobal('fetch', fetched);
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	localStorage.clear();
	idb.clear();
});

it('keeps a session the localStorage client stored, moved to the shared store', async () => {
	localStorage.setItem(KEY, session());
	const bridge = await bridgeAt('https://x.test');
	expect((await bridge.getSession())?.access_token).toBe('old');
	expect(localStorage.getItem(KEY)).toBeNull();
	expect(idb.has(KEY)).toBe(true);
});

it('signs in against the URL set before first use, back to the root', async () => {
	const bridge = await bridgeAt('https://x.test');
	const { url } = await bridge.signInWithOAuth('github');
	const authorize = new URL(url!);
	expect(authorize.origin).toBe('https://x.test');
	expect(authorize.pathname).toBe('/auth/v1/authorize');
	expect(authorize.searchParams.get('redirect_to')).toBe(
		`${window.location.origin}/`,
	);
});

describe('authBridge.signOut', () => {
	for (const [how, network] of [
		['rejects', () => Promise.reject(new TypeError('Failed to fetch'))],
		['hangs', () => new Promise(() => {})],
	] as const) {
		it(`resolves and drops the session when the network ${how}`, async () => {
			fetched.mockImplementation(network);
			localStorage.setItem(KEY, session());
			localStorage.setItem('theme', 'dark');
			const bridge = await bridgeAt('https://x.test');
			const done = bridge.signOut();
			await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
			await expect(done).resolves.toBeUndefined();
			expect(Object.keys(localStorage)).toEqual(['theme']);
			expect(idb.size).toBe(0);
			expect(await bridge.getSession()).toBeNull();
		});
	}
});

it('still has a client where site data is blocked', async () => {
	vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => {
		throw new DOMException('blocked', 'SecurityError');
	});
	const bridge = await bridgeAt('https://x.test');
	expect(await bridge.getSession()).toBeNull();
});
