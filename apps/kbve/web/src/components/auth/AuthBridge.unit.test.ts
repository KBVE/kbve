// @vitest-environment jsdom
import { SIGN_OUT_DEADLINE_MS } from '@kbve/astro/auth/deadline';
import { SUPABASE_URL } from '@/lib/supa-config';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const KEY = `sb-${new URL(SUPABASE_URL).hostname.split('.')[0]}-auth-token`;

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

/** jsdom has no IndexedDB, so this is the bridge's in-memory store. */
async function signedIn(over?: Record<string, unknown>) {
	const { authBridge } = await import('./AuthBridge');
	const store = authBridge['storage'];
	await store.setItem(KEY, session(over));
	return { authBridge, store };
}

const settled = (p: Promise<unknown>) =>
	p.then(
		() => 'ok',
		() => 'failed',
	);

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
});

describe('AuthBridge.signOut', () => {
	for (const [how, network] of [
		['rejects', () => Promise.reject(new TypeError('Failed to fetch'))],
		['hangs', () => new Promise(() => {})],
	] as const) {
		it(`drops the session when the network call ${how}`, async () => {
			fetched.mockImplementation(network);
			const { authBridge, store } = await signedIn();
			const done = settled(authBridge.signOut());
			await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
			expect(await done).toBe('failed');
			expect(String(fetched.mock.calls[0]?.[0])).toContain(
				'/logout?scope=global',
			);
			expect(await store.getItem(KEY)).toBeNull();
			expect(await authBridge.getSession()).toBeNull();
		});
	}

	it('drops a lapsed session when its refresh rejects', async () => {
		fetched.mockRejectedValue(new TypeError('Failed to fetch'));
		const { authBridge, store } = await signedIn({ expires_at: 1 });
		const done = settled(authBridge.signOut());
		await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
		expect(await done).toBe('failed');
		expect(await store.getItem(KEY)).toBeNull();
	});

	it('does not let an abandoned refresh put the session back', async () => {
		let answer: (r: Response) => void = () => {};
		fetched.mockImplementation(() => new Promise((ok) => (answer = ok)));
		const { authBridge, store } = await signedIn({ expires_at: 1 });
		const done = settled(authBridge.signOut());
		await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
		expect(await done).toBe('failed');
		answer(new Response(session(), { status: 200 }));
		await vi.advanceTimersByTimeAsync(1_000);
		expect(await store.getItem(KEY)).toBeNull();
	});

	it('resolves when the server answers', async () => {
		fetched.mockResolvedValue(new Response(null, { status: 204 }));
		const { authBridge, store } = await signedIn();
		await expect(authBridge.signOut()).resolves.toBeUndefined();
		expect(await store.getItem(KEY)).toBeNull();
	});
});

describe('AuthBridge.handleCallback', () => {
	it('signs in and leaves the token in no history entry', async () => {
		const jwt = ['{"alg":"HS256"}', '{"sub":"u1","exp":4102444800}', 'sig'].map(btoa).join('.');
		fetched.mockImplementation(async () => new Response(JSON.stringify({ id: 'u1' })));
		window.history.replaceState(
			null,
			'',
			`/auth/callback/?next=%2Fa#access_token=${jwt}&refresh_token=r&expires_in=3600&token_type=bearer`,
		);

		const { authBridge } = await import('./AuthBridge');
		const done = authBridge.handleCallback();
		await vi.advanceTimersByTimeAsync(1000);

		expect((await done)?.access_token).toBe(jwt);
		expect(window.location.search).toBe('?next=%2Fa');
		expect(window.location.href).not.toContain(jwt);
		window.history.back();
		await vi.advanceTimersByTimeAsync(1000);
		expect(window.location.pathname).toBe('/auth/callback/');
		expect(window.location.href).not.toContain(jwt);
	});
});
