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
	signedIn: boolean;
	hasCapability: boolean;
	loading: boolean;
	error: Error | null;
	signOut: () => void;
}

export interface KbveSession {
	ready: boolean;
	signedIn: boolean;
	userId: string;
	email: string | null;
	username: string | null;
	needsUsername: boolean;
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
		loading: !kbve.ready || (signedIn && !me && !error),
		error: signedIn && !me ? error : null,
		signOut: () => void signOut(),
	};
}
