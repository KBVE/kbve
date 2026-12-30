/** The slice of a Supabase user the profile shows. */
export interface ProfileUser {
	email?: string | null;
	user_metadata?: Record<string, unknown> | null;
	app_metadata?: Record<string, unknown> | null;
}

/**
 * Self-contained: the profile page inlines this so a remembered session paints
 * with the page, and the island derives the same fields from the live one.
 */
export function profileFields(user: ProfileUser): Record<string, string> {
	const meta = user.user_metadata ?? {};
	const said = (key: string) => (typeof meta[key] === 'string' ? (meta[key] as string) : '');
	const raw = user.app_metadata?.provider;
	const provider = typeof raw === 'string' && raw ? raw : 'unknown';
	const names: Record<string, string> = { github: 'GitHub', discord: 'Discord', twitch: 'Twitch' };
	return {
		name: said('full_name') || said('name') || user.email?.split('@')[0] || 'Adventurer',
		provider: `via ${names[provider] ?? provider}`,
		email: user.email ?? '',
		avatar: said('avatar_url'),
	};
}

/**
 * Self-contained, for the same reason. The gateway persists its session under
 * `sb-auth-token`; a session that lives only in AuthBridge's IndexedDB is not
 * readable before paint, and the page keeps its skeleton for it.
 */
export function readRememberedUser(): ProfileUser | null {
	try {
		const parsed = JSON.parse(localStorage.getItem('sb-auth-token') || 'null');
		const inner = parsed?.currentSession ?? parsed;
		return inner?.user?.id ? inner.user : null;
	} catch {
		return null;
	}
}
