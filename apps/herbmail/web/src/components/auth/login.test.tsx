import { act, cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { getContainerRenderer } from '@astrojs/react/container-renderer';
import { experimental_AstroContainer as AstroContainer } from 'astro/container';
import { loadRenderers } from 'astro:container';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { $auth, AuthPresets } from '@kbve/droid';
import Login from './Login.astro';
import ReactLogin from './ReactLogin';

vi.mock('@kbve/astro/auth/bootAuth', () => ({ bootAuth: async () => {} }));
vi.mock('@kbve/droid', async (original) => ({
	...(await original<typeof import('@kbve/droid')>()),
	SupabaseGateway: class {
		init = async () => {};
		getSession = async () => ({ session: null });
	},
}));

const FORGOT = 'https://kbve.com/auth/forgot/?from=herbmail';
const NEW_LINK = 'https://kbve.com/auth/new-link/?from=herbmail';

const gotrue = vi.fn<typeof fetch>();
const refuse = (status: number, code: string, message: string) =>
	gotrue.mockImplementation(
		async () =>
			new Response(JSON.stringify({ code, message }), {
				status,
				headers: { 'X-Supabase-Api-Version': '2024-01-01' },
			}),
	);

const page = await (
	await AstroContainer.create({ renderers: await loadRenderers([getContainerRenderer()]) })
).renderToString(Login);

let replace: ReturnType<typeof vi.fn>;

const open = async (search = '') => {
	replace = vi.fn();
	vi.stubGlobal('location', Object.assign(new URL(`https://herbmail.com/login/${search}`), { replace }));
	document.body.innerHTML = page;
	render(<ReactLogin />, { container: document.querySelector<HTMLElement>('astro-island')! });
	await act(async () => {});
};

const shown = (el: Element | null) => !!el && !el.closest('[hidden]');
const links = () =>
	[...document.querySelectorAll('a')].filter(shown).map((a) => [a.textContent, a.href]);
const alert = () => {
	const el = document.querySelector('[role=alert]');
	return shown(el) ? el!.querySelector('[data-bind=error]')!.textContent : null;
};
const fill = (name: string, value: string) => {
	document.querySelector<HTMLInputElement>(`input[name=${name}]`)!.value = value;
};
const submit = async () => {
	fill('email', 'ann@example.com');
	fill('password', 'correct horse');
	fill('username', 'ann');
	fill('confirm', 'correct horse');
	fireEvent.submit(document.querySelector('form')!);
	await waitFor(() => expect(gotrue).toHaveBeenCalled());
	await waitFor(() => expect(document.querySelector('[data-submit]')).toHaveProperty('disabled', false));
};

const FORGOT_LINK = ['Forgot your password?', FORGOT];
const OFFER = [
	['Set a new password to do that', FORGOT],
	['send a confirmation link', NEW_LINK],
];

beforeEach(() => {
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	gotrue.mockReset();
	vi.stubGlobal('fetch', gotrue);
	let solve: (t: string) => void;
	vi.stubGlobal('hcaptcha', {
		render: (_el: HTMLElement, opts: { callback(t: string): void }) => {
			solve = opts.callback;
			solve('solved');
			return 'w';
		},
		reset: () => solve('solved again'),
	});
	$auth.set({ ...$auth.get(), tone: 'anon', flags: AuthPresets.GUEST, id: '' });
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('signed out', () => {
	it('offers a new password, and no confirmation link before a refusal', async () => {
		await open();
		expect(links()).toEqual([FORGOT_LINK]);
		expect(alert()).toBeNull();
		expect(replace).not.toHaveBeenCalled();
	});

	it('offers no new password to someone making an account', async () => {
		await open('?mode=register');
		expect(links()).toEqual([]);
	});

	it('sends someone signed in on to their mail', async () => {
		$auth.set({ ...$auth.get(), tone: 'auth', flags: AuthPresets.USER, id: 'u1' });
		await open();
		expect(replace).toHaveBeenCalledWith('/inbox/');
	});
});

describe('a refused sign-in', () => {
	it('offers an unconfirmed address a new password first, then a confirmation link', async () => {
		refuse(400, 'email_not_confirmed', 'Email not confirmed');
		await open();
		await submit();
		expect(alert()).toBe('Confirm your email first.');
		expect(document.querySelector('[role=alert]')!.textContent).toContain(
			'Only if you chose this password yourself:',
		);
		expect(links()).toEqual([...OFFER, FORGOT_LINK]);
	});

	it('says no more than that the two do not match for any other address', async () => {
		refuse(400, 'invalid_credentials', 'Invalid login credentials');
		await open();
		await submit();
		expect(alert()).toBe('That email and password do not match.');
		expect(links()).toEqual([FORGOT_LINK]);
	});

	it('takes the offer back when the next try is refused for something else', async () => {
		refuse(400, 'email_not_confirmed', 'Email not confirmed');
		await open();
		await submit();
		gotrue.mockReset();
		refuse(429, 'over_request_rate_limit', 'Request rate limit reached');
		await submit();
		expect(alert()).toBe('Request rate limit reached');
		expect(links()).toEqual([FORGOT_LINK]);
	});
});

describe('the mail limit', () => {
	it('is shown to someone signing up, who is not told a mail was sent', async () => {
		const wait = 'For security purposes, you can only request this after 37 seconds.';
		refuse(429, 'over_email_send_rate_limit', wait);
		await open('?mode=register');
		await submit();
		expect(alert()).toBe(wait);
		expect(shown(document.querySelector('.hm-login-sent'))).toBe(false);
		expect(links()).toEqual([]);
	});
});

it('keeps its buttons still until the script is ready', async () => {
	document.body.innerHTML = page;
	const form = document.querySelector('form')!;
	const sent = vi.fn((e: Event) => e.preventDefault());
	form.addEventListener('submit', sent);
	expect(form.method).toBe('post');
	const waiting = [...document.querySelectorAll('button')];
	expect(waiting).toHaveLength(7);
	waiting.forEach((b) => b.click());
	expect(sent).not.toHaveBeenCalled();
	expect(waiting.every((b) => b.disabled)).toBe(true);

	await open();
	expect([...document.querySelectorAll('button')].some((b) => b.disabled)).toBe(false);
});
