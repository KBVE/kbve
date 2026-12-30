import { describe, expect, it, vi } from 'vitest';
import { createReset, readResetLink } from './resetPassword';

const no = (error: unknown) => vi.fn().mockResolvedValue({ data: {}, error });
const auth = (over: Record<string, unknown> = {}) => ({
	verifyOtp: no(null),
	setSession: no(null),
	updateUser: no(null),
	signOut: vi.fn().mockResolvedValue({ error: null }),
	...over,
});
const link = { tokenHash: 'hash' };

describe('reading a reset link', () => {
	it('takes the hash, and the site from where the mail was asked', () => {
		expect(
			readResetLink(
				'#token_hash=abc&to=https%3A%2F%2Fkbve.com%2Fauth%2Freset%2F%3Ffrom%3Djobs',
				'',
			),
		).toEqual({ link: { tokenHash: 'abc' }, site: 'jobs' });
	});

	it("takes the session of GoTrue's own mail", () => {
		expect(
			readResetLink('#access_token=a&refresh_token=r&type=recovery', '?from=herbmail'),
		).toEqual({ link: { accessToken: 'a', refreshToken: 'r' }, site: 'herbmail' });
	});

	it.each([
		'',
		'#error=access_denied&error_code=otp_expired',
		'#access_token=a&refresh_token=r&type=signup',
		'#access_token=a&type=recovery',
	])('finds no link in "%s"', (hash) =>
		expect(readResetLink(hash, '').link).toBeNull(),
	);

	it('names no site outside the list', () => {
		expect(
			readResetLink('#token_hash=a&to=https://evil.example/?from=evil', '').site,
		).toBe('kbve');
	});
});

describe('setting the password', () => {
	it('opens the link, sets the password and ends every session', async () => {
		const a = auth();
		expect(await createReset(a as never, link)('new-password')).toBe('done');
		expect(a.verifyOtp).toHaveBeenCalledWith({ type: 'recovery', token_hash: 'hash' });
		expect(a.updateUser).toHaveBeenCalledWith({ password: 'new-password' });
		expect(a.signOut).toHaveBeenCalledWith({ scope: 'global' });
	});

	it.each([
		['dead', { status: 403, code: 'otp_expired' }],
		['busy', { status: 429, code: 'over_request_rate_limit' }],
		['offline', { status: 503 }],
	])('%s: sets nothing when the link does not open', async (want, error) => {
		const a = auth({ verifyOtp: no(error) });
		expect(await createReset(a as never, link)('new-password')).toBe(want);
		expect(a.updateUser).not.toHaveBeenCalled();
	});

	it.each([
		['weak', { status: 422, code: 'weak_password' }],
		['same', { status: 422, code: 'same_password' }],
		['offline', { status: 0 }],
		['failed', { status: 500 }],
	])('%s: a refused password can be tried again on the opened link', async (want, error) => {
		const updateUser = vi
			.fn()
			.mockResolvedValueOnce({ data: {}, error })
			.mockResolvedValue({ data: {}, error: null });
		const a = auth({ updateUser });
		const set = createReset(a as never, link);
		expect(await set('first')).toBe(want);
		expect(a.signOut).not.toHaveBeenCalled();
		expect(await set('second')).toBe('done');
		expect(a.verifyOtp).toHaveBeenCalledOnce();
	});
});
