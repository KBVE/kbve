// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const gateway = vi.hoisted(() => ({ init: vi.fn(async () => {}) }));
vi.mock('@kbve/astro/auth/bootAuth', () => ({ bootAuth: async () => {} }));
vi.mock('@kbve/droid', async (original) => ({
	...(await original<typeof import('@kbve/droid')>()),
	SupabaseGateway: class {
		init = gateway.init;
	},
}));

let replace: ReturnType<typeof vi.fn>;

/** Opens /login as a mail link does, and boots the session from the address. */
const arrive = async (hash: string) => {
	replace = vi.fn();
	vi.stubGlobal('location', Object.assign(new URL(`https://jobs.kbve.com/login${hash}`), { replace }));
	vi.stubGlobal('history', { state: null, replaceState: vi.fn() });
	vi.resetModules();
	await (await import('./session')).initAuth();
};

beforeEach(() => {
	gateway.init.mockClear();
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	vi.stubGlobal('fetch', vi.fn());
});
afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

it('sends a used or expired mail link on to ask for a new one', async () => {
	await arrive('#error=access_denied&error_code=otp_expired&error_description=Email+link+is+invalid');
	expect(replace.mock.calls).toEqual([['https://kbve.com/auth/new-link/?from=jobs']]);
	expect(gateway.init).not.toHaveBeenCalled();
});

it.each([
	['opened signed out', ''],
	['refused for another reason', '#error=access_denied&error_code=user_banned&error_description=x'],
])('stays on the sign-in form when %s', async (_why, hash) => {
	await arrive(hash);
	expect(replace).not.toHaveBeenCalled();
	expect(gateway.init).toHaveBeenCalledOnce();
	const { $auth } = await import('@kbve/droid');
	expect($auth.get().tone).not.toBe('auth');
});
