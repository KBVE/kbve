import type { SupabaseClient } from '@supabase/supabase-js';
import { isOutage, readConfirmSite, type ConfirmSite } from './confirmLink';

/** Ours carries an unspent hash; GoTrue's default mail, already spent, a session. */
export type ResetLink =
	| { tokenHash: string }
	| { accessToken: string; refreshToken: string };

export function readResetLink(
	hash: string,
	search: string,
): { link: ResetLink | null; site: ConfirmSite } {
	const p = new URLSearchParams(hash.replace(/^#/, ''));
	const tokenHash = p.get('token_hash');
	const accessToken = p.get('access_token');
	const refreshToken = p.get('refresh_token');
	const to = p.get('to');
	return {
		link: tokenHash
			? { tokenHash }
			: accessToken && refreshToken && p.get('type') === 'recovery'
				? { accessToken, refreshToken }
				: null,
		site: readConfirmSite(to?.includes('?') ? to.slice(to.indexOf('?')) : search),
	};
}

export type ResetResult = 'done' | 'dead' | 'weak' | 'same' | 'busy' | 'offline' | 'failed';

type ResetAuth = Pick<
	SupabaseClient['auth'],
	'verifyOtp' | 'setSession' | 'updateUser' | 'signOut'
>;

/**
 * Spends the link and sets the password in one go. Give it a client of its own
 * that persists nothing, so the session already in the browser is not replaced.
 * A refused password keeps the opened link, which cannot be opened again.
 */
export function createReset(auth: ResetAuth, link: ResetLink) {
	let opened = false;
	return async (password: string): Promise<ResetResult> => {
		if (!opened) {
			const { error } =
				'tokenHash' in link
					? await auth.verifyOtp({ type: 'recovery', token_hash: link.tokenHash })
					: await auth.setSession({
							access_token: link.accessToken,
							refresh_token: link.refreshToken,
						});
			if (error) {
				if (error.code === 'over_request_rate_limit') return 'busy';
				return isOutage(error) ? 'offline' : 'dead';
			}
			opened = true;
		}
		const { error } = await auth.updateUser({ password });
		if (error) {
			if (error.code === 'weak_password') return 'weak';
			if (error.code === 'same_password') return 'same';
			return isOutage(error) ? 'offline' : 'failed';
		}
		// GoTrue ended the other sessions with the password change; this ends ours.
		await auth.signOut({ scope: 'global' }).catch(() => {});
		return 'done';
	};
}
