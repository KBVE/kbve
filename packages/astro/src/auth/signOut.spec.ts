import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthBridge } from './AuthBridge';
import { SIGN_OUT_DEADLINE_MS } from './deadline';
import { signOutSite } from './signOutSite';

const KEY = 'sb-x-auth-token';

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
	const bridge = new AuthBridge('https://x.test', 'anon');
	const store = bridge['storage'];
	await store.setItem(KEY, session(over));
	return { bridge, store };
}

const settled = (p: Promise<unknown>) =>
	p.then(
		() => 'ok',
		() => 'failed',
	);

let fetched: ReturnType<typeof vi.fn>;

beforeEach(() => {
	vi.useFakeTimers();
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	document.cookie = 'kbve_auth_token=old; Path=/';
	fetched = vi.fn();
	vi.stubGlobal('fetch', fetched);
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	localStorage.clear();
});

const hang = () => fetched.mockImplementation(() => new Promise(() => {}));
const reject = () => fetched.mockRejectedValue(new TypeError('Failed to fetch'));

describe('AuthBridge.signOut', () => {
	for (const [how, network] of [
		['rejects', reject],
		['hangs', hang],
	] as const) {
		it(`drops the session when the network call ${how}`, async () => {
			network();
			const { bridge, store } = await signedIn();
			const done = settled(bridge.signOut());
			await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
			expect(await done).toBe('failed');
			expect(String(fetched.mock.calls[0]?.[0])).toContain(
				'/logout?scope=global',
			);
			expect(await store.getItem(KEY)).toBeNull();
			expect(document.cookie).not.toContain('kbve_auth_token=old');
			expect(await bridge.getSession()).toBeNull();
		});

		it(`drops a lapsed session when its refresh ${how}`, async () => {
			network();
			const { bridge, store } = await signedIn({ expires_at: 1 });
			const done = settled(bridge.signOut());
			await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
			expect(await done).toBe('failed');
			expect(await store.getItem(KEY)).toBeNull();
		});
	}

	it('leaves a later sign-in alone when the abandoned call fails late', async () => {
		let fail: (e: Error) => void = () => {};
		fetched.mockImplementation(() => new Promise((_, no) => (fail = no)));
		const { bridge, store } = await signedIn();
		const done = settled(bridge.signOut());
		await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
		await done;
		await store.setItem(KEY, session({ access_token: 'new' }));
		fail(new TypeError('Failed to fetch'));
		await vi.advanceTimersByTimeAsync(1_000);
		expect(await store.getItem(KEY)).toContain('new');
	});

	it('does not let an abandoned refresh put the session back', async () => {
		let answer: (r: Response) => void = () => {};
		fetched.mockImplementation(() => new Promise((ok) => (answer = ok)));
		const { bridge, store } = await signedIn({ expires_at: 1 });
		const done = settled(bridge.signOut());
		await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
		await done;
		answer(new Response(session(), { status: 200 }));
		await vi.advanceTimersByTimeAsync(1_000);
		expect(await store.getItem(KEY)).toBeNull();
	});

	it('gives up on a store that never opens', async () => {
		const bridge = new AuthBridge('https://x.test', 'anon');
		bridge['storage']['ready'] = () => new Promise(() => {});
		const failed = bridge.signOut().catch((e: Error) => e.message);
		await vi.advanceTimersByTimeAsync(2 * SIGN_OUT_DEADLINE_MS);
		expect(await failed).toBe(`no answer in ${SIGN_OUT_DEADLINE_MS}ms`);
		expect(document.cookie).not.toContain('kbve_auth_token=old');
		const gone = settled(bridge.destroy());
		await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
		expect(await gone).toBe('ok');
	});

	it('throws the first error when the store cannot be cleared', async () => {
		reject();
		const { bridge, store } = await signedIn();
		vi.spyOn(store, 'clearAll').mockRejectedValue(new Error('blocked'));
		await expect(bridge.signOut()).rejects.toThrow('Failed to fetch');
	});

	it('resolves when the server answers', async () => {
		fetched.mockResolvedValue(new Response(null, { status: 204 }));
		const { bridge, store } = await signedIn();
		await expect(bridge.signOut()).resolves.toBeUndefined();
		expect(await store.getItem(KEY)).toBeNull();
	});
});

describe('signOutSite', () => {
	for (const [how, call] of [
		['rejects', () => Promise.reject(new Error('down'))],
		['hangs', () => new Promise<void>(() => {})],
	] as const) {
		it(`clears the stored session when the gateway ${how}`, async () => {
			localStorage.setItem(KEY, session());
			localStorage.setItem('sb-auth-token', session());
			localStorage.setItem('theme', 'dark');
			const bridge = {
				signOut: vi.fn(() => Promise.reject(new Error('down'))),
			};
			const done = settled(signOutSite(bridge, { signOut: call }));
			await vi.advanceTimersByTimeAsync(SIGN_OUT_DEADLINE_MS);
			expect(await done).toBe('ok');
			expect(bridge.signOut).toHaveBeenCalledOnce();
			expect(Object.keys(localStorage)).toEqual(['theme']);
		});
	}
});
