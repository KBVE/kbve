import { afterEach, describe, expect, it, vi } from 'vitest';
import { AuthBridge } from './AuthBridge';

vi.mock('@supabase/supabase-js', () => ({
	createClient: () => ({
		auth: {
			getSession: async () => ({
				data: { session: { access_token: 'jwt', provider_token: 'discord' } },
				error: null,
			}),
		},
	}),
}));

describe('AuthBridge with site data blocked', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('completes the callback when reading storage throws', async () => {
		const blocked = (name: string) =>
			Object.defineProperty(globalThis, name, {
				configurable: true,
				get() {
					throw new DOMException('denied', 'SecurityError');
				},
			});
		const session = Object.getOwnPropertyDescriptor(
			globalThis,
			'sessionStorage',
		);
		const local = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
		blocked('sessionStorage');
		blocked('localStorage');
		try {
			const bridge = new AuthBridge('https://x.test', 'anon');
			await expect(bridge.handleCallback()).resolves.toMatchObject({
				access_token: 'jwt',
			});
			expect(bridge.getProviderToken('discord')).toBeNull();
		} finally {
			if (session) Object.defineProperty(globalThis, 'sessionStorage', session);
			if (local) Object.defineProperty(globalThis, 'localStorage', local);
		}
	});
});
