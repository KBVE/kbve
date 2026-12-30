// @vitest-environment jsdom
import { useImperativeHandle, type Ref } from 'react';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { $auth } from '@kbve/droid';
import { LoginForm } from './LoginForm';

vi.mock('@hcaptcha/react-hcaptcha', () => ({
	default: ({ ref, onVerify }: { ref: Ref<unknown>; onVerify(t: string): void }) => {
		useImperativeHandle(ref, () => ({ resetCaptcha: () => {} }));
		return (
			<button type="button" onClick={() => onVerify('solved')}>
				I am human
			</button>
		);
	},
}));

const FORGOT_LINK = ['Forgot your password?', 'https://kbve.com/auth/forgot/?from=jobs'];
const OFFER = [
	['Set a new password to do that', 'https://kbve.com/auth/forgot/?from=jobs'],
	['send a confirmation link', 'https://kbve.com/auth/new-link/?from=jobs'],
];

const gotrue = vi.fn<typeof fetch>();
const refuse = (status: number, code: string, message: string) =>
	gotrue.mockImplementation(
		async () =>
			new Response(JSON.stringify({ code, message }), {
				status,
				headers: { 'X-Supabase-Api-Version': '2024-01-01' },
			}),
	);

const links = () =>
	screen.queryAllByRole('link').map((a) => [a.textContent, (a as HTMLAnchorElement).href]);
const alert = () => screen.queryByRole('alert')?.textContent ?? null;
const type = (placeholder: string, value: string) =>
	fireEvent.change(screen.getByPlaceholderText(placeholder), { target: { value } });
const submit = async (label: string) => {
	type('Email', 'ann@example.com');
	type('Password', 'correct horse');
	fireEvent.click(screen.getByText('I am human'));
	fireEvent.click(screen.getByRole('button', { name: label }));
	await waitFor(() => expect(gotrue).toHaveBeenCalled());
	await screen.findByRole('button', { name: label });
};

beforeEach(() => {
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	gotrue.mockReset();
	vi.stubGlobal('fetch', gotrue);
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('signed out', () => {
	it('offers a new password, and no confirmation link before a refusal', () => {
		render(<LoginForm />);
		expect(links()).toEqual([FORGOT_LINK]);
		expect(alert()).toBeNull();
	});

	it('offers no new password to someone making an account', () => {
		render(<LoginForm />);
		fireEvent.click(screen.getByRole('button', { name: 'Create one' }));
		expect(links()).toEqual([]);
	});
});

describe('a refused sign-in', () => {
	it('offers an unconfirmed address a new password first, then a confirmation link', async () => {
		refuse(400, 'email_not_confirmed', 'Email not confirmed');
		render(<LoginForm />);
		await submit('Sign in');
		expect(alert()).toBe(
			'Confirm your email first. Set a new password to do that.' +
				'Only if you chose this password yourself: send a confirmation link.',
		);
		expect(links()).toEqual([...OFFER, FORGOT_LINK]);
		expect($auth.get().tone).not.toBe('auth');
	});

	it('says no more than that they are wrong for any other address', async () => {
		refuse(400, 'invalid_credentials', 'Invalid login credentials');
		render(<LoginForm />);
		await submit('Sign in');
		expect(alert()).toBe('Invalid login credentials');
		expect(links()).toEqual([FORGOT_LINK]);
	});

	it('takes the offer back when the next try is refused for something else', async () => {
		refuse(400, 'email_not_confirmed', 'Email not confirmed');
		render(<LoginForm />);
		await submit('Sign in');
		gotrue.mockReset();
		refuse(429, 'over_request_rate_limit', 'Request rate limit reached');
		await submit('Sign in');
		expect(alert()).toBe('Request rate limit reached');
		expect(links()).toEqual([FORGOT_LINK]);
	});
});

describe('the mail limit', () => {
	it('is shown to someone signing up, who is not told a mail was sent', async () => {
		const wait = 'For security purposes, you can only request this after 37 seconds.';
		refuse(429, 'over_email_send_rate_limit', wait);
		render(<LoginForm />);
		fireEvent.click(screen.getByRole('button', { name: 'Create one' }));
		type('Confirm password', 'correct horse');
		fireEvent.click(screen.getByRole('checkbox'));
		await submit('Create account');
		expect(alert()).toBe(wait);
		expect(screen.queryByText(/Check your email/)).toBeNull();
		expect(links()).toEqual([]);
	});
});
