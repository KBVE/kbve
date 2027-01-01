import { expect, it, vi } from 'vitest';
import { $auth } from '@kbve/droid';
import { authBridge, initSupa } from './supa';

const boot = vi.hoisted(() => ({ stillStored: async () => false }));
vi.mock('@kbve/astro/auth/bootAuth', () => ({
	bootAuth: async (_gateway: unknown, _bridge: unknown, stillStored: () => Promise<boolean>) => {
		boot.stillStored = stillStored;
	},
}));
vi.mock('@kbve/droid', async (original) => ({
	...(await original<typeof import('@kbve/droid')>()),
	SupabaseGateway: class {
		init = async () => {};
	},
}));

it("keeps the health check from signing out the page's own session only", async () => {
	await initSupa();
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'ann' });
	const stored = vi.spyOn(authBridge, 'storedUserId');
	stored.mockResolvedValue('ann');
	expect(await boot.stillStored()).toBe(true);
	stored.mockResolvedValue('bob');
	expect(await boot.stillStored()).toBe(false);
	stored.mockResolvedValue(null);
	expect(await boot.stillStored()).toBe(false);
	stored.mockRejectedValue(new Error('unreadable'));
	await expect(boot.stillStored()).rejects.toThrow('unreadable');
});
