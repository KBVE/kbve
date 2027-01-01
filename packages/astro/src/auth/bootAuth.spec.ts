import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { $auth, type SupabaseGateway } from '@kbve/droid';

const HEALTH_CHECK_MS = 5 * 60 * 1000;

const boot = async (stillStored?: () => Promise<boolean>) => {
	vi.resetModules();
	const { bootAuth } = await import('./bootAuth');
	let session: object | null = { user: { id: 'u1' }, expires_at: Date.now() };
	const gateway = { getSession: async () => ({ session }), on: () => () => {} };
	await bootAuth(gateway as unknown as SupabaseGateway, undefined, stillStored);
	const { $auth: auth } = await import('@kbve/droid');
	expect(auth.get().tone).toBe('auth');
	session = null;
	await vi.advanceTimersByTimeAsync(HEALTH_CHECK_MS);
	return auth.get().tone;
};

beforeEach(() => {
	vi.useFakeTimers();
	vi.spyOn(console, 'log').mockImplementation(() => {});
});

afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
	$auth.set({ ...$auth.get(), tone: 'loading' });
});

it('signs out at a health check that finds no session', async () => {
	expect(await boot()).toBe('anon');
	expect(await boot(async () => false)).toBe('anon');
});

it('signs nobody out whose session is still stored', async () => {
	expect(await boot(async () => true)).toBe('auth');
	expect(await boot(() => Promise.reject(new Error('unreadable')))).toBe('auth');
});
