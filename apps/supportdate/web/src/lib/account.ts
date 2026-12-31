export type Mode = 'signin' | 'register';

export interface Entry {
	email: string;
	password: string;
	again: string;
	username: string;
}

/** What to fix before anything is sent, or null. */
export function problem(mode: Mode, entry: Entry): string | null {
	if (!/^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)+$/.test(entry.email))
		return 'Enter a valid email address.';
	if (entry.password.length < 8)
		return 'Passwords are at least 8 characters.';
	if (mode === 'signin') return null;
	if (!/^[a-zA-Z][a-zA-Z0-9_]{2,23}$/.test(entry.username))
		return 'Usernames are 3 to 24 letters, numbers or underscores, starting with a letter.';
	return entry.password === entry.again
		? null
		: 'The two passwords do not match.';
}

export function describe(error: unknown): string {
	const message = (error as { message?: string } | null)?.message ?? '';
	if (/invalid login credentials/i.test(message))
		return 'That email and password do not match.';
	if (/already registered/i.test(message))
		return 'That email already has an account. Sign in instead.';
	if (/captcha/i.test(message)) return 'The captcha expired. Solve it again.';
	if (/fetch|network/i.test(message))
		return 'Could not reach the sign-in server. Try again.';
	return message || 'Something went wrong. Try again.';
}

/** For what the page shows only; the server checks the token's signature. */
function claim(token: string, name: string): string | null {
	try {
		const part = token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/');
		const value = JSON.parse(atob(part))[name];
		return typeof value === 'string' && value ? value : null;
	} catch {
		return null;
	}
}

export const usernameOf = (token: string): string | null =>
	claim(token, 'kbve_username');

/** What the address of the callback page brings. `sessionId` is null for a token that names none. */
export type Return =
	{ came: 'error' | 'nothing' } | { came: 'token'; sessionId: string | null };

export function readReturn(hash: string, search: string): Return {
	const parts = [hash.replace(/^#/, ''), search].map(
		(part) => new URLSearchParams(part),
	);
	if (
		parts.some((part) =>
			['error', 'error_code', 'error_description'].some((key) =>
				part.has(key),
			),
		)
	)
		return { came: 'error' };
	const token = parts.map((part) => part.get('access_token')).find(Boolean);
	return token
		? { came: 'token', sessionId: claim(token, 'session_id') }
		: { came: 'nothing' };
}

/** Every new bridge signs in from the address it finds, so what a return brought goes after one use. */
export function forgetReturn({
	history,
	location,
}: {
	history: Pick<History, 'state' | 'replaceState'>;
	location: Pick<Location, 'pathname'>;
}): void {
	history.replaceState(history.state, '', location.pathname);
}

/**
 * A session from before outlives a failed return, so having one does not prove this sign-in.
 * Each sign-in has its own `session_id`, and a refresh keeps it.
 */
export function isFrom(
	back: Return,
	session: { access_token: string },
): boolean {
	if (back.came !== 'token') return back.came === 'nothing';
	return (
		back.sessionId !== null &&
		back.sessionId === claim(session.access_token, 'session_id')
	);
}
