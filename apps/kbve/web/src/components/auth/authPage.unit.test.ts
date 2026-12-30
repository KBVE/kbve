// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { bindLogin, setAuthStatus } from './authPage';

const buttonHtml = (provider: string) =>
	'<button type="button" class="auth-button ' +
	provider +
	'" data-provider="' +
	provider +
	'"><span data-auth-label>Sign in with ' +
	provider +
	'</span></button>';

beforeEach(() => {
	document.body.innerHTML =
		'<div id="root">' +
		['google', 'github', 'twitch', 'discord'].map(buttonHtml).join('') +
		'</div>';
});

const root = () => document.getElementById('root')!;
const btn = (p: string) =>
	root().querySelector<HTMLButtonElement>('[data-provider="' + p + '"]')!;

describe('bindLogin', () => {
	it('starts OAuth for the clicked provider and locks the buttons', async () => {
		const signInWithOAuth = vi.fn().mockResolvedValue({});
		bindLogin(
			root(),
			async () => ({ getSession: vi.fn(), signInWithOAuth }),
			'',
		);
		btn('discord').click();
		expect(btn('discord').textContent).toBe('Signing in...');
		await new Promise((r) => setTimeout(r));
		expect(signInWithOAuth).toHaveBeenCalledWith('discord', null, null);
		expect(btn('github').disabled).toBe(true);
		expect(btn('discord').textContent).toBe('Signing in...');
	});

	it('restores the buttons when sign-in fails', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		const signInWithOAuth = vi.fn().mockRejectedValue(new Error('x'));
		bindLogin(
			root(),
			async () => ({ getSession: vi.fn(), signInWithOAuth }),
			'',
		);
		btn('github').click();
		await new Promise((r) => setTimeout(r));
		expect(btn('github').disabled).toBe(false);
		expect(btn('github').textContent).toBe('Sign in with github');
	});

	it('restores the buttons and shows the error when the bridge fails to load', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		root().insertAdjacentHTML('beforeend', '<p data-auth-error hidden></p>');
		bindLogin(root(), () => Promise.reject(new Error('chunk')), '');
		btn('github').click();
		await new Promise((r) => setTimeout(r));
		expect(btn('github').disabled).toBe(false);
		expect(
			root().querySelector('[data-auth-error]')!.hasAttribute('hidden'),
		).toBe(false);
	});

	it('does not look up a session without a gate redirect', () => {
		const getSession = vi.fn();
		bindLogin(
			root(),
			async () => ({ getSession, signInWithOAuth: vi.fn() }),
			'',
		);
		expect(getSession).not.toHaveBeenCalled();
	});
});

describe('setAuthStatus', () => {
	it('updates the text and hides the spinner', () => {
		document.body.innerHTML =
			'<div id="root"><div data-auth-spinner></div><div data-auth-message>a</div><div data-auth-sub>b</div></div>';
		setAuthStatus(
			{
				message: 'Authentication failed',
				sub: 'Redirecting...',
				loading: false,
			},
			root(),
		);
		expect(root().querySelector('[data-auth-message]')!.textContent).toBe(
			'Authentication failed',
		);
		expect(root().querySelector('[data-auth-sub]')!.textContent).toBe(
			'Redirecting...',
		);
		expect(
			root().querySelector('[data-auth-spinner]')!.hasAttribute('hidden'),
		).toBe(true);
	});

	it('carries a same-origin next path into the OAuth start', async () => {
		const signInWithOAuth = vi.fn().mockResolvedValue({});
		const next = '/auth/consent?authorization_id=X';
		bindLogin(
			root(),
			async () => ({ getSession: vi.fn(), signInWithOAuth }),
			'?next=' + encodeURIComponent(next),
		);
		btn('github').click();
		await new Promise((r) => setTimeout(r));
		expect(signInWithOAuth).toHaveBeenCalledWith('github', null, next);
	});
});
