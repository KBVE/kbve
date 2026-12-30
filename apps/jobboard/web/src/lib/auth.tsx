// Capability is profile existence (backend /auth/me): a talent_profiles row makes
// a taker, a client_profiles row a poster. A signed-in member not yet vetted has none.

import { useQuery } from '@tanstack/react-query';
import { useSession } from '@kbve/astro/auth/useSession';
import { fetchAuthMe } from '../api/client';
import { signOut, useClaims } from './session';

export interface CurrentUser {
	id: string;
	handle: string;
	display_name: string;
	can_take: boolean;
	can_post: boolean;
}

export interface SessionState {
	user: CurrentUser | null;
	/** Signed in (valid session), regardless of vetting/capabilities. */
	signedIn: boolean;
	/** Approved as taker or poster. */
	hasCapability: boolean;
	/** Still resolving the session or /auth/me. */
	loading: boolean;
	/** /auth/me did not answer, so the capabilities are not known. */
	error: Error | null;
	signOut: () => void;
}

export interface KbveSession {
	ready: boolean;
	signedIn: boolean;
	userId: string;
	email: string | null;
	username: string | null;
	/** Signed in, claims read, and the token carries no KBVE username. */
	needsUsername: boolean;
	/** Signed out, or signed in with the token's claims read. */
	settled: boolean;
}

export function useKbveSession(): KbveSession {
	const session = useSession();
	const claims = useClaims();
	const signedIn = session.authenticated && !!session.userId;
	const resolved = signedIn && claims.userId === session.userId;
	const username =
		session.username ?? (resolved ? claims.username : null) ?? null;
	return {
		ready: session.ready,
		signedIn,
		userId: session.userId,
		email: resolved ? claims.email : null,
		username,
		needsUsername: resolved && !username,
		settled: !signedIn || resolved,
	};
}

export function useAuth(): SessionState {
	const kbve = useKbveSession();
	const { signedIn } = kbve;

	const { data: me, error } = useQuery({
		queryKey: ['auth-me'],
		queryFn: fetchAuthMe,
		enabled: signedIn,
		staleTime: 30_000,
	});

	const name = kbve.username ?? me?.username ?? null;
	const user: CurrentUser | null = signedIn
		? {
				id: kbve.userId,
				handle: name ?? kbve.email ?? kbve.userId,
				display_name: name ?? kbve.email ?? 'Member',
				can_take: me?.talent_profile ?? false,
				can_post: me?.client_profile ?? false,
			}
		: null;

	return {
		user,
		signedIn,
		hasCapability: !!(user?.can_take || user?.can_post),
		// Not isLoading: that is false while the saved cache is still being restored.
		loading: !kbve.ready || (signedIn && !me && !error),
		error: signedIn && !me ? error : null,
		signOut: () => void signOut(),
	};
}
