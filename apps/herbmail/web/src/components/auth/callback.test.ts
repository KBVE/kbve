import { experimental_AstroContainer as AstroContainer } from 'astro/container';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import Callback from '../../pages/auth/callback.astro';
import source from '../../pages/auth/callback.astro?raw';

vi.mock('@kbve/astro/auth/bootAuth', () => ({ bootAuth: async () => {} }));
vi.mock('@kbve/droid', async (original) => ({
	...(await original<typeof import('@kbve/droid')>()),
	SupabaseGateway: class {
		init = async () => {};
		getSession = async () => ({ session: null });
	},
}));

const page = await (await AstroContainer.create()).renderToString(Callback);
const gotrue = vi.fn<typeof fetch>();
let replace: ReturnType<typeof vi.fn>;

const arrive = async (hash: string) => {
	replace = vi.fn();
	vi.stubGlobal('location', Object.assign(new URL(`https://herbmail.com/auth/callback${hash}`), { replace }));
	document.documentElement.innerHTML = page;
	vi.resetModules();
	await (await import('./callback')).finishSignIn();
};
const message = () => document.querySelector('.message')!.textContent;

beforeEach(() => {
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	vi.stubGlobal('fetch', gotrue);
	vi.useFakeTimers({ toFake: ['setTimeout'] });
});
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

// Astro compiles a page's script for the browser only, so a rendered page cannot run it.
it('runs when the page opens', () => {
	expect(source).toMatch(/<script>[^<]*void finishSignIn\(\);\s*<\/script>/);
});

it('sends a used or expired link on to ask for a new one', async () => {
	await arrive('#error=access_denied&error_code=otp_expired&error_description=Email+link+is+invalid');
	expect(replace.mock.calls).toEqual([['https://kbve.com/auth/new-link/?from=herbmail']]);
	expect(message()).toBe('Completing sign-in…');
});

it.each([
	['opened signed out, with no link', ''],
	['refused for another reason', '#error=access_denied&error_code=user_banned'],
])('says so and goes back to the sign-in form when %s', async (_why, hash) => {
	await arrive(hash);
	expect(message()).toBe('Authentication failed');
	expect(replace).not.toHaveBeenCalled();
	vi.advanceTimersByTime(2000);
	expect(replace.mock.calls).toEqual([['/login/']]);
	expect(gotrue).not.toHaveBeenCalled();
});
