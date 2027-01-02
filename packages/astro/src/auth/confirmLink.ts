import type { AuthError, SupabaseClient } from '@supabase/supabase-js';

const LANDING = {
	kbve: 'https://kbve.com/auth/callback/',
	herbmail: 'https://herbmail.com/auth/callback',
	jobs: 'https://jobs.kbve.com/login',
	supportdate: 'https://supportdate.com/auth/callback/',
} as const;

export type ConfirmSite = keyof typeof LANDING;

const LOGIN: Record<ConfirmSite, string> = {
	kbve: 'https://kbve.com/login/',
	herbmail: 'https://herbmail.com/login/',
	jobs: 'https://jobs.kbve.com/login',
	supportdate: 'https://supportdate.com/login/',
};

export const newLinkHref = (site: ConfirmSite): string =>
	`https://kbve.com/auth/new-link/?from=${site}`;

export const forgotHref = (site: ConfirmSite): string =>
	`https://kbve.com/auth/forgot/?from=${site}`;

export const UNCONFIRMED = {
	text: 'Confirm your email first.',
	reset: 'Set a new password to do that',
	keepLead: 'Only if you chose this password yourself:',
	keep: 'send a confirmation link',
} as const;

export function readConfirmSite(search: string): ConfirmSite {
	const from = new URLSearchParams(search).get('from') ?? '';
	return Object.hasOwn(LANDING, from) ? (from as ConfirmSite) : 'kbve';
}

export function siteOf(url: string): ConfirmSite {
	const sites = Object.keys(LANDING) as ConfirmSite[];
	return (
		sites.find((s) => URL.canParse(url) && new URL(LANDING[s]).origin === new URL(url).origin) ??
		'kbve'
	);
}

export const loginHrefOf = (site: ConfirmSite): string => LOGIN[site];

export const isUnconfirmed = (err: unknown): boolean =>
	(err as { code?: string } | null)?.code === 'email_not_confirmed';

export const isDeadLink = (hash: string): boolean =>
	new URLSearchParams(hash.replace(/^#/, '')).get('error_code') === 'otp_expired';

export type NewLinkResult = 'asked' | 'captcha' | 'email' | 'busy' | 'offline';

const OUTAGE = new Set([0, 502, 503, 520, 521, 522, 523, 524]);
export const isOutage = (error: { status?: number }): boolean => OUTAGE.has(error.status ?? 0);

function answer(error: Pick<AuthError, 'code' | 'status'> | null): NewLinkResult {
	if (!error) return 'asked';
	if (error.code === 'captcha_failed') return 'captcha';
	if (error.code === 'validation_failed') return 'email';
	if (error.code === 'over_request_rate_limit') return 'busy';
	return isOutage(error) ? 'offline' : 'asked';
}

export async function requestNewLink(
	auth: Pick<SupabaseClient['auth'], 'resend'>,
	params: { email: string; captchaToken: string; site: ConfirmSite },
): Promise<NewLinkResult> {
	const { error } = await auth.resend({
		type: 'signup',
		email: params.email,
		options: {
			captchaToken: params.captchaToken,
			emailRedirectTo: LANDING[params.site],
		},
	});
	return answer(error);
}

export async function requestReset(
	auth: Pick<SupabaseClient['auth'], 'resetPasswordForEmail'>,
	params: { email: string; captchaToken: string; site: ConfirmSite },
): Promise<NewLinkResult> {
	const { error } = await auth.resetPasswordForEmail(params.email, {
		captchaToken: params.captchaToken,
		redirectTo: `https://kbve.com/auth/reset/?from=${params.site}`,
	});
	return answer(error);
}
