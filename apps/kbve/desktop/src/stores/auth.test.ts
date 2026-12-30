import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import type { Refreshed, Session } from '@kbve/tauri';
import { access, freshAccess, usableSession, useAuthStore } from './auth';
import { useKbveProfileStore } from './kbveProfile';

const {
	authApi,
	onAuthCallback,
	openUrl,
	loadSession,
	saveSession,
	invoke,
	listen,
} = vi.hoisted(() => ({
		authApi: {
			authorizeUrl: vi.fn(),
			complete: vi.fn(),
			restore: vi.fn(),
			session: vi.fn(),
			refresh: vi.fn(),
			signOut: vi.fn(),
		},
		onAuthCallback: vi.fn(),
		openUrl: vi.fn(),
		loadSession: vi.fn(),
		saveSession: vi.fn(),
		invoke: vi.fn(),
		listen: vi.fn(),
	}));

vi.mock('@tauri-apps/api/core', () => ({
	invoke: (cmd: string, args?: unknown) =>
		args === undefined ? invoke(cmd) : invoke(cmd, args),
}));

vi.mock('@tauri-apps/api/event', () => ({
	listen: (event: string, cb: (e: { payload: string }) => void) =>
		listen(event, cb),
}));

vi.mock('@kbve/tauri', () => ({
	authApi,
	onAuthCallback,
	toAuthUser: (session: Session) => ({
		id: session.user.id,
		email: session.user.email ?? undefined,
		name: session.user.email ?? undefined,
	}),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
	openUrl: (url: string) => openUrl(url),
}));

vi.mock('../lib/persist', () => ({
	loadSession: () => loadSession(),
	saveSession: (s: Session | null) => saveSession(s),
}));

function session(overrides: Partial<Session> = {}): Session {
	return {
		access_token: 'acc',
		refresh_token: 'ref',
		token_type: 'bearer',
		expires_in: 3600,
		expires_at: Math.floor(Date.now() / 1000) + 3600,
		user: {
			id: 'user-1',
			email: 'a@kbve.com',
			role: 'authenticated',
			aud: null,
			user_metadata: {},
			app_metadata: {},
			created_at: null,
			updated_at: null,
		},
		...overrides,
	};
}

const fresh = (session: Session): Refreshed => ({ kind: 'fresh', session });

describe('Auth Store', () => {
	beforeEach(() => {
		vi.clearAllMocks();
		useAuthStore.setState({
			session: null,
			user: null,
			phase: 'anon',
			error: null,
			link: null,
			waiting: false,
			initialized: false,
		});
		onAuthCallback.mockResolvedValue(() => undefined);
		listen.mockResolvedValue(() => undefined);
		invoke.mockImplementation(async (cmd: string) => {
			if (cmd === 'auth_loopback')
				return 'http://127.0.0.1:5555/auth/callback';
			if (cmd === 'auth_web_session') return { kind: 'unsupported' };
			return undefined;
		});
		loadSession.mockResolvedValue(null);
		saveSession.mockResolvedValue(undefined);
	});

	describe('a session ended outside a refresh', () => {
		async function signedInThenTold(native: Session | null) {
			loadSession.mockResolvedValue(session());
			authApi.restore.mockResolvedValue(undefined);
			authApi.session.mockResolvedValue(native);
			await useAuthStore.getState().init();
			expect(useAuthStore.getState().restored).toBe(true);
			const ended = listen.mock.calls.find((c) => c[0] === 'auth://ended');
			ended?.[1]({ payload: null });
			await new Promise((done) => setTimeout(done));
			return useAuthStore.getState();
		}

		it('signs out, asks for a sign-in and forgets the stored session', async () => {
			const state = await signedInThenTold(null);
			expect(state.phase).toBe('anon');
			expect(state.session).toBeNull();
			expect(state.restored).toBe(false);
			expect(state.error).toContain('Sign in again');
			expect(saveSession).toHaveBeenLastCalledWith(null);
		});

		it('is not taken for the session held since', async () => {
			const state = await signedInThenTold(session());
			expect(state.phase).toBe('authed');
			expect(saveSession).not.toHaveBeenCalled();
		});
	});

	describe('init', () => {
		it('stays anon with no stored session', async () => {
			await useAuthStore.getState().init();
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.session).toBeNull();
			expect(authApi.restore).not.toHaveBeenCalled();
		});

		it('restores a stored session and becomes authed', async () => {
			const stored = session();
			loadSession.mockResolvedValue(stored);
			authApi.restore.mockResolvedValue(undefined);
			await useAuthStore.getState().init();
			const state = useAuthStore.getState();
			expect(authApi.restore).toHaveBeenCalledWith(stored);
			expect(state.phase).toBe('authed');
			expect(state.session).toBe(stored);
			expect(state.user?.id).toBe('user-1');
			expect(authApi.refresh).not.toHaveBeenCalled();
		});

		it('refreshes a near-expiry stored session', async () => {
			const stored = session({
				expires_at: Math.floor(Date.now() / 1000) + 60,
			});
			const renewed = session({ access_token: 'acc2' });
			loadSession.mockResolvedValue(stored);
			authApi.restore.mockResolvedValue(undefined);
			authApi.refresh.mockResolvedValue(fresh(renewed));
			await useAuthStore.getState().init();
			const state = useAuthStore.getState();
			expect(state.session).toBe(renewed);
			expect(saveSession).toHaveBeenCalledWith(renewed);
			expect(state.phase).toBe('authed');
		});

		it('keeps the saved sign-in when it cannot be restored', async () => {
			loadSession.mockResolvedValue(session());
			authApi.restore.mockRejectedValue(new Error('bad'));
			await useAuthStore.getState().init();
			expect(saveSession).not.toHaveBeenCalled();
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.error).toContain('bad');
		});

		it('is idempotent', async () => {
			await useAuthStore.getState().init();
			await useAuthStore.getState().init();
			expect(onAuthCallback).toHaveBeenCalledTimes(1);
		});

		it('completes auth when the deep-link callback fires', async () => {
			let cb: ((url: string) => void) | null = null;
			onAuthCallback.mockImplementation(
				async (fn: (url: string) => void) => {
					cb = fn;
					return () => undefined;
				},
			);
			const s = session();
			authApi.complete.mockResolvedValue(s);
			await useAuthStore.getState().init();
			expect(cb).not.toBeNull();
			await (cb as unknown as (url: string) => Promise<void>)(
				'kbve-desktop://auth/callback#access_token=x',
			);
			const state = useAuthStore.getState();
			expect(authApi.complete).toHaveBeenCalledWith(
				'kbve-desktop://auth/callback#access_token=x',
			);
			expect(saveSession).toHaveBeenCalledWith(s);
			expect(state.phase).toBe('authed');
			expect(state.user?.id).toBe('user-1');
		});

		it('returns to anon with error when callback completion fails', async () => {
			let cb: ((url: string) => void) | null = null;
			onAuthCallback.mockImplementation(
				async (fn: (url: string) => void) => {
					cb = fn;
					return () => undefined;
				},
			);
			authApi.complete.mockRejectedValue(new Error('exchange failed'));
			await useAuthStore.getState().init();
			expect(cb).not.toBeNull();
			await (cb as unknown as (url: string) => Promise<void>)(
				'kbve-desktop://auth/callback#access_token=x',
			);
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.error).toContain('exchange failed');
		});
	});

	describe('signInWith on macOS', () => {
		function sheet(result: Promise<unknown>) {
			invoke.mockImplementation(async (cmd: string) =>
				cmd === 'auth_web_session' ? result : undefined,
			);
		}

		it('completes from the url the auth sheet returns, without a browser', async () => {
			sheet(
				Promise.resolve({
					kind: 'done',
					url: 'kbve-desktop://auth/callback#access_token=x',
				}),
			);
			const s = session();
			authApi.complete.mockResolvedValue(s);
			await useAuthStore.getState().signInWith('github');
			expect(invoke).toHaveBeenCalledWith('auth_web_session', {
				provider: 'github',
			});
			expect(authApi.complete).toHaveBeenCalledWith(
				'kbve-desktop://auth/callback#access_token=x',
			);
			expect(openUrl).not.toHaveBeenCalled();
			expect(authApi.authorizeUrl).not.toHaveBeenCalled();
			const state = useAuthStore.getState();
			expect(state.phase).toBe('authed');
			expect(state.link).toBeNull();
		});

		it('a sheet closed by the user returns to the sign-in choice', async () => {
			sheet(Promise.resolve({ kind: 'cancelled' }));
			await useAuthStore.getState().signInWith('github');
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.error).toBeNull();
			expect(openUrl).not.toHaveBeenCalled();
		});

		it('cancel closes the sheet and ignores what it returns after', async () => {
			let close: (v: unknown) => void = () => undefined;
			sheet(new Promise((r) => (close = r)));
			const pending = useAuthStore.getState().signInWith('github');
			useAuthStore.getState().cancelSignIn();
			expect(invoke).toHaveBeenCalledWith('auth_web_session_cancel');
			close({ kind: 'done', url: 'kbve-desktop://auth/callback#x' });
			await pending;
			expect(authApi.complete).not.toHaveBeenCalled();
			expect(useAuthStore.getState().phase).toBe('anon');
		});

		it('times out, closes the sheet and says so', async () => {
			vi.useFakeTimers();
			try {
				sheet(new Promise(() => undefined));
				void useAuthStore.getState().signInWith('github');
				vi.advanceTimersByTime(5 * 60 * 1000);
				const state = useAuthStore.getState();
				expect(state.phase).toBe('anon');
				expect(state.error).toContain('timed out');
				expect(invoke).toHaveBeenCalledWith('auth_web_session_cancel');
			} finally {
				vi.useRealTimers();
			}
		});
	});

	describe('signInWith', () => {
		it('opens the authorize url and enters authing', async () => {
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().signInWith('github');
			expect(invoke).toHaveBeenCalledWith('auth_loopback');
			expect(authApi.authorizeUrl).toHaveBeenCalledWith(
				'github',
				'http://127.0.0.1:5555/auth/callback',
			);
			expect(openUrl).toHaveBeenCalledWith('https://auth.example/x');
			expect(useAuthStore.getState().phase).toBe('authing');
		});

		it('keeps the link to copy or open again while waiting', async () => {
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().signInWith('github');
			expect(useAuthStore.getState().link).toBe('https://auth.example/x');
			await useAuthStore.getState().reopenSignIn();
			expect(openUrl).toHaveBeenCalledTimes(2);
			useAuthStore.getState().cancelSignIn();
			expect(useAuthStore.getState().link).toBeNull();
		});

		it('still completes from the deep link', async () => {
			let cb: ((url: string) => Promise<void>) | null = null;
			onAuthCallback.mockImplementation(
				async (fn: (url: string) => Promise<void>) => {
					cb = fn;
					return () => undefined;
				},
			);
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			authApi.complete.mockResolvedValue(session());
			await useAuthStore.getState().init();
			await useAuthStore.getState().signInWith('github');
			await (cb as unknown as (url: string) => Promise<void>)(
				'kbve-desktop://auth/callback#access_token=x',
			);
			const state = useAuthStore.getState();
			expect(state.phase).toBe('authed');
			expect(state.link).toBeNull();
		});

		it('times out to anon with a message', async () => {
			vi.useFakeTimers();
			try {
				authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
				await useAuthStore.getState().signInWith('github');
				vi.advanceTimersByTime(5 * 60 * 1000);
				const state = useAuthStore.getState();
				expect(state.phase).toBe('anon');
				expect(state.error).toContain('timed out');
				expect(state.link).toBeNull();
			} finally {
				vi.useRealTimers();
			}
		});

		it('cancel returns to anon', async () => {
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().signInWith('github');
			useAuthStore.getState().cancelSignIn();
			expect(useAuthStore.getState().phase).toBe('anon');
			expect(useAuthStore.getState().error).toBeNull();
		});

		it('completes from the loopback event', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			const s = session();
			authApi.complete.mockResolvedValue(s);
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().init();
			expect(listen).toHaveBeenCalledWith('auth://callback', expect.any(Function));
			await useAuthStore.getState().signInWith('github');
			deliver?.({
				payload:
					'http://127.0.0.1:5555/auth/done?access_token=a&refresh_token=b',
			});
			await vi.waitFor(() =>
				expect(useAuthStore.getState().phase).toBe('authed'),
			);
			expect(authApi.complete).toHaveBeenCalledWith(
				'http://127.0.0.1:5555/auth/done?access_token=a&refresh_token=b',
			);
		});

		it('shows the provider refusal from the callback', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().init();
			await useAuthStore.getState().signInWith('github');
			deliver?.({
				payload:
					'http://127.0.0.1:5555/auth/done?error=access_denied&error_description=User+denied',
			});
			await vi.waitFor(() =>
				expect(useAuthStore.getState().error).toBe('User denied'),
			);
			expect(authApi.complete).not.toHaveBeenCalled();
		});

		it('ignores a loopback callback from a cancelled attempt', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			let port = 5555;
			invoke.mockImplementation(async (cmd: string) => {
				if (cmd === 'auth_loopback')
					return `http://127.0.0.1:${port++}/auth/callback`;
				if (cmd === 'auth_web_session') return { kind: 'unsupported' };
				return undefined;
			});
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			authApi.complete.mockResolvedValue(session());
			await useAuthStore.getState().init();
			await useAuthStore.getState().signInWith('github');
			useAuthStore.getState().cancelSignIn();
			expect(invoke).toHaveBeenCalledWith('auth_web_session_cancel');
			deliver?.({
				payload: 'http://127.0.0.1:5555/auth/done?access_token=a&refresh_token=b',
			});
			await useAuthStore.getState().signInWith('discord');
			deliver?.({
				payload: 'http://127.0.0.1:5555/auth/done?access_token=a&refresh_token=b',
			});
			await Promise.resolve();
			expect(authApi.complete).not.toHaveBeenCalled();
			expect(useAuthStore.getState().phase).toBe('authing');
		});

		it('a sign-in cancelled while completing is not kept', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			let resolve: (s: Session) => void = () => undefined;
			authApi.complete.mockReturnValue(new Promise((r) => (resolve = r)));
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().init();
			await useAuthStore.getState().signInWith('github');
			deliver?.({
				payload: 'http://127.0.0.1:5555/auth/done?access_token=a&refresh_token=b',
			});
			await vi.waitFor(() => expect(authApi.complete).toHaveBeenCalled());
			useAuthStore.getState().cancelSignIn();
			resolve(session());
			await vi.waitFor(() => expect(authApi.signOut).toHaveBeenCalled());
			expect(saveSession).not.toHaveBeenCalled();
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.session).toBeNull();
		});

		it('a stale completion waits its turn and never undoes a newer sign-in', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			let port = 5555;
			invoke.mockImplementation(async (cmd: string) => {
				if (cmd === 'auth_loopback')
					return `http://127.0.0.1:${port++}/auth/callback`;
				if (cmd === 'auth_web_session') return { kind: 'unsupported' };
				return undefined;
			});
			const a = session({ access_token: 'a' });
			const b = session({ access_token: 'b' });
			let resolveA: (s: Session) => void = () => undefined;
			authApi.complete
				.mockReturnValueOnce(new Promise((r) => (resolveA = r)))
				.mockResolvedValueOnce(b);
			let releaseSave: () => void = () => undefined;
			saveSession.mockReturnValueOnce(
				new Promise<void>((r) => (releaseSave = r)),
			);
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().init();

			await useAuthStore.getState().signInWith('github');
			deliver?.({ payload: 'http://127.0.0.1:5555/auth/done?access_token=a' });
			await vi.waitFor(() => expect(authApi.complete).toHaveBeenCalledTimes(1));
			useAuthStore.getState().cancelSignIn();

			await useAuthStore.getState().signInWith('discord');
			deliver?.({ payload: 'http://127.0.0.1:5556/auth/done?access_token=b' });
			await Promise.resolve();
			expect(authApi.complete).toHaveBeenCalledTimes(1);

			resolveA(a);
			await vi.waitFor(() => expect(saveSession).toHaveBeenCalledWith(b));
			expect(authApi.signOut).toHaveBeenCalledTimes(1);
			expect(authApi.signOut.mock.invocationCallOrder[0]).toBeLessThan(
				authApi.complete.mock.invocationCallOrder[1],
			);
			releaseSave();
			await vi.waitFor(() =>
				expect(useAuthStore.getState().phase).toBe('authed'),
			);
			expect(useAuthStore.getState().session).toBe(b);
			expect(authApi.signOut).toHaveBeenCalledTimes(1);
			expect(saveSession).not.toHaveBeenCalledWith(a);
		});

		it('a sign-in cancelled while saving is put back', async () => {
			let deliver: ((e: { payload: string }) => void) | undefined;
			listen.mockImplementation(
				async (_: string, cb: (e: { payload: string }) => void) => {
					deliver = cb;
					return () => undefined;
				},
			);
			const s = session();
			authApi.complete.mockResolvedValue(s);
			let releaseSave: () => void = () => undefined;
			saveSession.mockReturnValueOnce(
				new Promise<void>((r) => (releaseSave = r)),
			);
			authApi.authorizeUrl.mockResolvedValue('https://auth.example/x');
			await useAuthStore.getState().init();
			await useAuthStore.getState().signInWith('github');
			deliver?.({ payload: 'http://127.0.0.1:5555/auth/done?access_token=a' });
			await vi.waitFor(() => expect(saveSession).toHaveBeenCalledWith(s));
			useAuthStore.getState().cancelSignIn();
			releaseSave();
			await vi.waitFor(() => expect(authApi.signOut).toHaveBeenCalled());
			expect(saveSession).toHaveBeenLastCalledWith(null);
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.session).toBeNull();
		});

		it('returns to anon on failure', async () => {
			authApi.authorizeUrl.mockRejectedValue(new Error('offline'));
			await useAuthStore.getState().signInWith('discord');
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.error).toContain('offline');
		});
	});

	describe('signOut', () => {
		it('clears session, user and persistence', async () => {
			const s = session();
			useAuthStore.setState({
				session: s,
				user: { id: 'user-1' },
				phase: 'authed',
			});
			authApi.signOut.mockResolvedValue(undefined);
			await useAuthStore.getState().signOut();
			const state = useAuthStore.getState();
			expect(authApi.signOut).toHaveBeenCalled();
			expect(saveSession).toHaveBeenCalledWith(null);
			expect(state.session).toBeNull();
			expect(state.user).toBeNull();
			expect(state.phase).toBe('anon');
		});
	});

	describe('a refresh without an answer', () => {
		const expired = () => session({ access_token: 'old', expires_at: 1 });
		const offline = 'network error: offline';

		beforeEach(() => {
			vi.useFakeTimers();
			loadSession.mockResolvedValue(expired());
			authApi.restore.mockResolvedValue(undefined);
			authApi.signOut.mockResolvedValue(undefined);
		});
		afterEach(async () => {
			await useAuthStore.getState().signOut();
			vi.useRealTimers();
		});

		it('at the start keeps the saved sign-in and says it is waiting', async () => {
			authApi.refresh.mockRejectedValue(offline);
			await useAuthStore.getState().init();
			expect(saveSession).not.toHaveBeenCalled();
			const state = useAuthStore.getState();
			expect(state.phase).toBe('authed');
			expect(state.user?.id).toBe('user-1');
			expect(state.waiting).toBe(true);
			expect(state.error).toBeNull();
		});

		it('is asked again, ever less often, until there is one', async () => {
			authApi.refresh.mockRejectedValue(offline);
			await useAuthStore.getState().init();
			await vi.advanceTimersByTimeAsync(4_999);
			expect(authApi.refresh).toHaveBeenCalledTimes(1);
			await vi.advanceTimersByTimeAsync(1);
			expect(authApi.refresh).toHaveBeenCalledTimes(2);
			await vi.advanceTimersByTimeAsync(10_000);
			expect(authApi.refresh).toHaveBeenCalledTimes(3);
			await vi.advanceTimersByTimeAsync(20_000 + 40_000 + 60_000);
			expect(authApi.refresh).toHaveBeenCalledTimes(6);

			const renewed = session({ access_token: 'new' });
			authApi.refresh.mockResolvedValue(fresh(renewed));
			await vi.advanceTimersByTimeAsync(60_000);
			const state = useAuthStore.getState();
			expect(state.session).toBe(renewed);
			expect(state.waiting).toBe(false);
			expect(saveSession).toHaveBeenLastCalledWith(renewed);
			await vi.advanceTimersByTimeAsync(600_000);
			expect(authApi.refresh).toHaveBeenCalledTimes(7);
		});

		it('is asked again as soon as the network is back', async () => {
			authApi.refresh.mockRejectedValue(offline);
			await useAuthStore.getState().init();
			authApi.refresh.mockResolvedValue(fresh(session()));
			window.dispatchEvent(new Event('online'));
			await vi.advanceTimersByTimeAsync(0);
			expect(useAuthStore.getState().waiting).toBe(false);
			window.dispatchEvent(new Event('online'));
			await vi.advanceTimersByTimeAsync(0);
			expect(authApi.refresh).toHaveBeenCalledTimes(2);
		});

		it('does not hold the window back while a request hangs', async () => {
			authApi.refresh.mockReturnValue(
				new Promise((_, reject) =>
					setTimeout(() => reject(new Error('timeout')), 30_000),
				),
			);
			void useAuthStore.getState().init();
			useAuthStore.setState({ ready: false });
			await vi.advanceTimersByTimeAsync(3_000);
			expect(useAuthStore.getState().ready).toBe(true);
			expect(useAuthStore.getState().phase).toBe('authed');
			await vi.advanceTimersByTimeAsync(27_000);
			expect(useAuthStore.getState().waiting).toBe(true);
			expect(saveSession).not.toHaveBeenCalled();
		});

		it('never hands out the token that ran out, and hands out the new one by itself', async () => {
			authApi.refresh.mockRejectedValue(offline);
			await useAuthStore.getState().init();
			expect(await access()).toEqual({ kind: 'waiting' });
			expect(authApi.refresh).toHaveBeenCalledTimes(1);
			const request = vi.spyOn(globalThis, 'fetch');
			await useKbveProfileStore.getState().load(true);
			await useKbveProfileStore.getState().loadBalance(true);
			expect(request).not.toHaveBeenCalled();
			request.mockRestore();

			const got = usableSession();
			const renewed = session({ access_token: 'new' });
			authApi.refresh.mockResolvedValue(fresh(renewed));
			await vi.advanceTimersByTimeAsync(5_000);
			expect(await got).toBe(renewed);
		});

		it('near the end of a token still valid hands that one out', async () => {
			const near = session({
				expires_at: Math.floor(Date.now() / 1000) + 60,
			});
			useAuthStore.setState({ session: near, phase: 'authed' });
			authApi.refresh.mockRejectedValue(offline);
			expect(await access()).toEqual({ kind: 'held', session: near });
			expect(await usableSession(true)).toBe(near);
			await vi.advanceTimersByTimeAsync(61_000);
			expect(await access()).toEqual({ kind: 'waiting' });
		});

		it('says it waits when a refresh hangs past the end of the token', async () => {
			useAuthStore.setState({ session: expired(), phase: 'authed' });
			let answer: (r: Refreshed) => void = () => undefined;
			authApi.refresh.mockReturnValue(new Promise((r) => (answer = r)));
			const got = access();
			await vi.advanceTimersByTimeAsync(3_000);
			expect(await got).toEqual({ kind: 'waiting' });
			expect(useAuthStore.getState().waiting).toBe(true);
			const back = usableSession();
			await useAuthStore.getState().signOut();
			expect(await back).toBeNull();
			answer(fresh(session()));
			await vi.advanceTimersByTimeAsync(0);
			expect(useAuthStore.getState().session).toBeNull();
		});

		it('is not asked for again after a sign-out', async () => {
			authApi.refresh.mockRejectedValue(offline);
			await useAuthStore.getState().init();
			await useAuthStore.getState().signOut();
			expect(useAuthStore.getState().waiting).toBe(false);
			window.dispatchEvent(new Event('online'));
			await vi.advanceTimersByTimeAsync(600_000);
			expect(authApi.refresh).toHaveBeenCalledTimes(1);
			expect(saveSession).toHaveBeenLastCalledWith(null);
		});
	});

	describe('a session Supabase refuses', () => {
		it('at the start deletes the saved sign-in and says why', async () => {
			loadSession.mockResolvedValue(session({ expires_at: 1 }));
			authApi.restore.mockResolvedValue(undefined);
			authApi.refresh.mockResolvedValue({ kind: 'ended' });
			await useAuthStore.getState().init();
			expect(saveSession).toHaveBeenCalledTimes(1);
			expect(saveSession).toHaveBeenCalledWith(null);
			const state = useAuthStore.getState();
			expect(state.phase).toBe('anon');
			expect(state.session).toBeNull();
			expect(state.error).toContain('no longer valid');
		});

		it('leaves a sign-in already under way alone', async () => {
			useAuthStore.setState({ session: session(), phase: 'authing' });
			authApi.refresh.mockResolvedValue({ kind: 'ended' });
			expect(await freshAccess(true)).toBe(false);
			const state = useAuthStore.getState();
			expect(state.phase).toBe('authing');
			expect(state.session).toBeNull();
			expect(state.error).toBeNull();
		});
	});

	describe('a session that ended is never put back', () => {
		const old = () => session({ access_token: 'old', expires_at: 1 });
		const later = <T>() => {
			let resolve: (v: T) => void = () => undefined;
			const promise = new Promise<T>((r) => (resolve = r));
			return { promise, resolve };
		};
		const signedInWith = (s: Session) =>
			useAuthStore.setState({ session: s, phase: 'authed' });
		/** What auth.json holds, when the first write is the slowest. */
		function disk(first: Promise<void>): { held: Session | null } {
			const file = { held: null as Session | null };
			saveSession.mockImplementation(async (s: Session | null) => {
				file.held = s;
			});
			saveSession.mockImplementationOnce(async (s: Session | null) => {
				await first;
				file.held = s;
			});
			return file;
		}

		it('by a refresh answered after the sign-out', async () => {
			signedInWith(old());
			const answer = later<Refreshed>();
			authApi.refresh.mockReturnValue(answer.promise);
			const refresh = freshAccess();
			await useAuthStore.getState().signOut();
			answer.resolve(fresh(session({ access_token: 'refreshed' })));
			expect(await refresh).toBe(false);
			expect(saveSession).toHaveBeenCalledTimes(1);
			expect(saveSession).toHaveBeenLastCalledWith(null);
			expect(useAuthStore.getState().session).toBeNull();
		});

		it('by a refresh still saving at the sign-out', async () => {
			signedInWith(old());
			const slow = later<void>();
			const file = disk(slow.promise);
			authApi.refresh.mockResolvedValue(fresh(session()));
			const refresh = freshAccess();
			await vi.waitFor(() => expect(saveSession).toHaveBeenCalled());
			const out = useAuthStore.getState().signOut();
			await new Promise((r) => setTimeout(r));
			slow.resolve();
			await Promise.all([refresh, out]);
			expect(file.held).toBeNull();
			expect(useAuthStore.getState().session).toBeNull();
		});

		it('by a refresh answered after another account signed in', async () => {
			let finish: (url: string) => Promise<void> = async () => undefined;
			onAuthCallback.mockImplementation(async (fn: typeof finish) => {
				finish = fn;
				return () => undefined;
			});
			await useAuthStore.getState().init();
			signedInWith(old());
			const answer = later<Refreshed>();
			authApi.refresh.mockReturnValue(answer.promise);
			const refresh = freshAccess();
			const second = session({ access_token: 'second' });
			authApi.complete.mockResolvedValue(second);
			await finish('kbve-desktop://auth/callback#access_token=x');
			answer.resolve(fresh(session({ access_token: 'refreshed' })));
			await refresh;
			expect(useAuthStore.getState().session).toBe(second);
			expect(saveSession).toHaveBeenCalledTimes(1);
			expect(saveSession).toHaveBeenLastCalledWith(second);
		});

		it('by the start-up restore, once another sign-in took over', async () => {
			let finish: (url: string) => Promise<void> = async () => undefined;
			onAuthCallback.mockImplementation(async (fn: typeof finish) => {
				finish = fn;
				return () => undefined;
			});
			const stored = later<Session>();
			loadSession.mockReturnValue(stored.promise);
			const start = useAuthStore.getState().init();
			await vi.waitFor(() => expect(loadSession).toHaveBeenCalled());
			const second = session({ access_token: 'second' });
			authApi.complete.mockResolvedValue(second);
			await finish('kbve-desktop://auth/callback#access_token=x');
			stored.resolve(old());
			await start;
			expect(authApi.restore).not.toHaveBeenCalled();
			expect(useAuthStore.getState().session).toBe(second);
			expect(saveSession).toHaveBeenLastCalledWith(second);
		});

		it('by the start-up refresh, when a sign-in took over during it', async () => {
			let finish: (url: string) => Promise<void> = async () => undefined;
			onAuthCallback.mockImplementation(async (fn: typeof finish) => {
				finish = fn;
				return () => undefined;
			});
			loadSession.mockResolvedValue(old());
			authApi.restore.mockResolvedValue(undefined);
			const answer = later<Refreshed>();
			authApi.refresh.mockReturnValue(answer.promise);
			const start = useAuthStore.getState().init();
			await vi.waitFor(() => expect(authApi.refresh).toHaveBeenCalled());
			const second = session({ access_token: 'second' });
			authApi.complete.mockResolvedValue(second);
			await finish('kbve-desktop://auth/callback#access_token=x');
			answer.resolve({ kind: 'superseded' });
			await start;
			expect(useAuthStore.getState().session).toBe(second);
			expect(saveSession).toHaveBeenLastCalledWith(second);
		});

		it('by a sign-in still completing at the sign-out', async () => {
			let finish: (url: string) => Promise<void> = async () => undefined;
			onAuthCallback.mockImplementation(async (fn: typeof finish) => {
				finish = fn;
				return () => undefined;
			});
			await useAuthStore.getState().init();
			signedInWith(old());
			const answer = later<Session>();
			authApi.complete.mockReturnValue(answer.promise);
			const done = finish('kbve-desktop://auth/callback#access_token=x');
			await vi.waitFor(() => expect(authApi.complete).toHaveBeenCalled());
			await useAuthStore.getState().signOut();
			answer.resolve(session({ access_token: 'second' }));
			await done;
			expect(authApi.signOut).toHaveBeenCalledTimes(2);
			expect(authApi.restore).not.toHaveBeenCalled();
			expect(useAuthStore.getState().session).toBeNull();
			expect(saveSession).toHaveBeenLastCalledWith(null);
		});
	});
});
