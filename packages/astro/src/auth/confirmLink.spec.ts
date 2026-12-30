import { describe, expect, it, vi } from 'vitest';
import {
	forgotHref,
	isDeadLink,
	isUnconfirmed,
	loginHrefOf,
	newLinkHref,
	readConfirmSite,
	requestNewLink,
	requestReset,
	siteOf,
} from './confirmLink';

const ask = (error: unknown, site: 'kbve' | 'herbmail' | 'jobs' = 'kbve') => {
	const resend = vi.fn().mockResolvedValue({ data: {}, error });
	return {
		resend,
		result: requestNewLink({ resend } as never, {
			email: 'a@example.test',
			captchaToken: 'solved',
			site,
		}),
	};
};

describe('asking for a new link', () => {
	it.each([
		['kbve', 'https://kbve.com/auth/callback/'],
		['herbmail', 'https://herbmail.com/auth/callback'],
		['jobs', 'https://jobs.kbve.com/login'],
		['supportdate', 'https://supportdate.com/auth/callback/'],
	] as const)('%s: sends the captcha and lands on its own page', async (site, page) => {
		const { resend, result } = ask(null, site);
		expect(await result).toBe('asked');
		expect(resend).toHaveBeenCalledWith({
			type: 'signup',
			email: 'a@example.test',
			options: { captchaToken: 'solved', emailRedirectTo: page },
		});
	});

	it.each([
		['the per-address wait', { status: 429, code: 'over_email_send_rate_limit' }],
		['a failed send', { status: 500, code: 'unexpected_failure' }],
		['a send that timed out', { status: 504, code: 'request_timeout' }],
	])('answers %s like an address with no account', async (_, error) => {
		expect(await ask(error).result).toBe('asked');
	});

	it.each([
		['captcha', { status: 400, code: 'captcha_failed' }],
		['email', { status: 400, code: 'validation_failed' }],
		['busy', { status: 429, code: 'over_request_rate_limit' }],
		['offline', { status: 0 }],
		['offline', { status: 503 }],
	])('says %s, which is true of any address', async (want, error) => {
		expect(await ask(error).result).toBe(want);
	});
});

describe('asking for a reset', () => {
	const reset = (error: unknown) => {
		const resetPasswordForEmail = vi.fn().mockResolvedValue({ data: {}, error });
		return {
			resetPasswordForEmail,
			result: requestReset({ resetPasswordForEmail } as never, {
				email: 'a@example.test',
				captchaToken: 'solved',
				site: 'jobs',
			}),
		};
	};

	it('sends the captcha and comes back to the reset page', async () => {
		const { resetPasswordForEmail, result } = reset(null);
		expect(await result).toBe('asked');
		expect(resetPasswordForEmail).toHaveBeenCalledWith('a@example.test', {
			captchaToken: 'solved',
			redirectTo: 'https://kbve.com/auth/reset/?from=jobs',
		});
	});

	it.each([
		['asked', { status: 429, code: 'over_email_send_rate_limit' }],
		['asked', { status: 500, code: 'unexpected_failure' }],
		['captcha', { status: 400, code: 'captcha_failed' }],
		['email', { status: 400, code: 'validation_failed' }],
		['busy', { status: 429, code: 'over_request_rate_limit' }],
		['offline', { status: 503 }],
	])('answers %s', async (want, error) => {
		expect(await reset(error).result).toBe(want);
	});
});

describe('the link between sites', () => {
	it('carries the site there and back', () => {
		for (const href of [newLinkHref('herbmail'), forgotHref('herbmail')])
			expect(loginHrefOf(readConfirmSite(new URL(href).search))).toBe(
				'https://herbmail.com/login/',
			);
	});

	it.each(['', '?from=https://evil.example', '?from=toString', '?from=__proto__'])(
		'reads %s as kbve.com',
		(search) => expect(readConfirmSite(search)).toBe('kbve'),
	);
});

it.each([
	['https://herbmail.com/auth/callback', 'herbmail'],
	['https://jobs.kbve.com/login', 'jobs'],
	['https://supportdate.com/auth/callback/', 'supportdate'],
	['https://kbve.com/auth/callback/', 'kbve'],
	['https://rareicon.com/auth/callback', 'kbve'],
	['https://herbmail.com.evil.example/', 'kbve'],
	['kbve://auth/callback', 'kbve'],
	['', 'kbve'],
])('reads the site of "%s" as %s', (url, site) => expect(siteOf(url)).toBe(site));

it('knows an unconfirmed refusal and a dead link by their codes', () => {
	expect(isUnconfirmed({ code: 'email_not_confirmed' })).toBe(true);
	expect(isUnconfirmed({ code: 'invalid_credentials' })).toBe(false);
	expect(isUnconfirmed(null)).toBe(false);
	expect(isDeadLink('#error=access_denied&error_code=otp_expired')).toBe(true);
	expect(isDeadLink('#access_token=x&type=signup')).toBe(false);
	expect(isDeadLink('')).toBe(false);
});
