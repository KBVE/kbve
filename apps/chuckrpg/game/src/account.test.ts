import { describe, expect, it, vi } from 'vitest';
import { holder, joining, named, refused } from './account';

const token = (claims: object) => `x.${Buffer.from(JSON.stringify(claims)).toString('base64url')}.x`;

describe('an account', () => {
	it('is called by its own name, or else by what its provider calls it', () => {
		expect(named(token({ kbve_username: 'Zoë', user_metadata: { full_name: 'Other' } }))).toBe('Zoë');
		expect(named(token({ kbve_username: ' ', user_metadata: { full_name: 'Other' } }))).toBe('Other');
		expect(named(token({ kbve_username: 'a'.repeat(80) }))).toHaveLength(24);
	});

	it('never shows an address for a name, nor fails on what is not a token', () => {
		expect([token({ email: 'a@b.c' }), token({ kbve_username: 5 }), '', 'x.!.x'].map(named)).toEqual([null, null, null, null]);
	});

	it('is known by its id, or not at all', () => {
		expect([token({ sub: 'a-1' }), token({}), 'x', ''].map(holder)).toEqual(['a-1', null, null, null]);
	});

	it('knows a page that was sent back with a refusal', () => {
		expect(['#error=access_denied&error_description=No', '?error=x&error_description=No', '#access_token=1', ''].map((end) => refused(`https://a.b/psx/${end}`))).toEqual([true, true, false, false]);
	});

	it('is not taken for left when its token could not be renewed', async () => {
		vi.resetModules();
		vi.stubGlobal('location', new URL('https://a.b/psx/'));
		const session = { is: null as { access_token: string } | null, renews: true };
		vi.doMock('@kbve/astro/auth/AuthBridge', () => ({
			AuthBridge: class {
				getSession = async (within = 30) => (session.renews || within < 0 ? session.is : null);
			},
		}));
		try {
			const { token } = await import('./account');
			expect(await token()).toBeNull();
			session.is = { access_token: 'x' };
			expect(await token()).toBe('x');
			session.renews = false;
			await expect(token()).rejects.toThrow();
		} finally {
			vi.doUnmock('@kbve/astro/auth/AuthBridge');
			vi.unstubAllGlobals();
		}
	});

	it('is had by Google, Twitch or Discord, or gone without', () => {
		expect(joining().rows.map((r) => r.does)).toEqual(['join google', 'join twitch', 'join discord', 'guest', 'back']);
	});

	it('can always be gone back from', () => {
		expect(joining().rows.at(-1)?.does).toBe('back');
	});
});
