// @vitest-environment jsdom
import { createElement } from 'react';
import { cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const auth = vi.hoisted(() => ({
	getSession: vi.fn(),
	refreshSession: vi.fn(),
	signInWithOAuth: vi.fn(),
	signInWithPassword: vi.fn(),
}));
const supa = vi.hoisted(() => ({
	initSupa: vi.fn(),
	getSession: vi.fn(),
	connectWebSocket: vi.fn(),
}));

vi.mock('@supabase/supabase-js', () => ({ createClient: () => ({ auth }) }));
vi.mock('@/lib/supa', () => ({ initSupa: supa.initSupa, getSupa: () => supa }));

import { authBridge } from './AuthBridge';
import ReactAuthCallback from './ReactAuthCallback';

const JWT = 'aa.bb.cc';
const ok = { data: { session: { access_token: JWT } }, error: null };

let at: { href: string; search: string; hash: string; origin: string; replace: ReturnType<typeof vi.fn> };
let sockets: string[];

const returnTo = (search = '', hash = '') => {
	at = {
		href: `https://kbve.com/auth/callback${search}`,
		search,
		hash,
		origin: 'https://kbve.com',
		replace: vi.fn(),
	};
	Object.defineProperty(window, 'location', { configurable: true, value: at });
	render(createElement(ReactAuthCallback));
};

beforeEach(() => {
	vi.resetAllMocks();
	vi.spyOn(console, 'error').mockImplementation(() => {});
	auth.getSession.mockResolvedValue(ok);
	supa.getSession.mockResolvedValue({ session: { access_token: JWT } });
	sockets = [];
	vi.stubGlobal(
		'WebSocket',
		class {
			constructor(url: string) {
				sockets.push(url);
			}
		},
	);
});

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

describe('coming back from OAuth', () => {
	it('boots the gateway on the stored session, then lands home', async () => {
		returnTo();
		await vi.waitFor(() => expect(at.href).toBe('/'));
		expect(auth.getSession).toHaveBeenCalled();
		expect(supa.initSupa).toHaveBeenCalledOnce();
		expect(supa.getSession).toHaveBeenCalled();
	});

	it('asks for no socket, whose URL would carry the session token', async () => {
		returnTo();
		await vi.waitFor(() => expect(at.href).toBe('/'));
		expect(supa.connectWebSocket).not.toHaveBeenCalled();
		expect(sockets).toEqual([]);
	});

	it('returns to the page that asked', async () => {
		returnTo('?next=%2Fdashboard%2Fvm%2F');
		await vi.waitFor(() => expect(at.href).toBe('/dashboard/vm/'));
	});

	it('hands a gated host its token', async () => {
		const posted: string[][] = [];
		const submit = vi
			.spyOn(HTMLFormElement.prototype, 'submit')
			.mockImplementation(function (this: HTMLFormElement) {
				posted.push([this.action, this.querySelector('input')?.value ?? '']);
			});
		returnTo('?redirect_to=https%3A%2F%2Fgrafana.kbve.com%2Fd%2Fabc');
		await vi.waitFor(() =>
			expect(posted).toEqual([['https://grafana.kbve.com/d/abc', JWT]]),
		);
		submit.mockRestore();
	});

	it('waits for the worker to see the session', async () => {
		supa.getSession.mockResolvedValueOnce({ session: null });
		returnTo();
		await vi.waitFor(() => expect(at.href).toBe('/'));
		expect(supa.getSession).toHaveBeenCalledTimes(2);
	});

	it('boots nothing when the exchange gave no session', async () => {
		auth.getSession.mockResolvedValue({ data: { session: null }, error: null });
		returnTo();
		await vi.waitFor(() => expect(auth.getSession).toHaveBeenCalled());
		await new Promise((r) => setTimeout(r));
		expect(supa.initSupa).not.toHaveBeenCalled();
		expect(at.href).toContain('/auth/callback');
	});
});

describe('coming back from a mail link', () => {
	it('sends a used or expired link on to ask for a new one', async () => {
		returnTo('', '#error=access_denied&error_code=otp_expired');
		await vi.waitFor(() =>
			expect(at.replace).toHaveBeenCalledWith('https://kbve.com/auth/new-link/?from=kbve'),
		);
		expect(auth.getSession).not.toHaveBeenCalled();
	});
});

describe('signing in and refreshing', () => {
	it('starts OAuth back to the callback', async () => {
		returnTo();
		auth.signInWithOAuth.mockResolvedValue({ data: {}, error: null });
		await authBridge.signInWithOAuth('github', null, '/dashboard/');
		expect(auth.signInWithOAuth.mock.calls[0][0]).toMatchObject({
			provider: 'github',
			options: { redirectTo: 'https://kbve.com/auth/callback?next=%2Fdashboard%2F' },
		});
	});

	it('comes back to the page it was started from', async () => {
		auth.signInWithOAuth.mockResolvedValue({ data: {}, error: null });
		Object.assign(at, { pathname: '/forum/t/a-thread', search: '', hash: '#ca1' });
		await authBridge.signInWithOAuth('github');
		expect(auth.signInWithOAuth.mock.lastCall![0].options.redirectTo).toBe(
			'https://kbve.com/auth/callback?next=%2Fforum%2Ft%2Fa-thread%23ca1',
		);
	});

	it('signs in with a password', async () => {
		auth.signInWithPassword.mockResolvedValue(ok);
		const got = await authBridge.signInWithPassword({
			email: 'a@b.c',
			password: 'p',
			captchaToken: 'h',
		});
		expect(got.session?.access_token).toBe(JWT);
	});

	it('refreshes the session, and says when it cannot', async () => {
		const fresh = { access_token: 'dd.ee.ff' };
		auth.refreshSession.mockResolvedValueOnce({ data: { session: fresh }, error: null });
		expect(await authBridge.refreshSession()).toEqual(fresh);
		auth.refreshSession.mockResolvedValueOnce({ data: {}, error: new Error('expired') });
		await expect(authBridge.refreshSession()).rejects.toThrow('expired');
	});
});
