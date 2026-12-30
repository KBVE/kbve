import {
	ALL_PROVIDERS,
	PROVIDERS as AUTH_PROVIDERS,
} from '../../auth/providers';
import type { SetUsernameRequest } from '@kbve/proto/profile-schema';
import { atom, computed } from 'nanostores';
import { withDeadline } from '../../auth/deadline';
import { getChatApiBase, whenChatHost } from './registry';

export type AuthState = 'loading' | 'auth' | 'anon' | 'no-username';

export const $authState = atom<AuthState>('loading');
export const $authToken = atom<string>('');
export const $avatarUrl = atom<string>('');

// Readiness signals — two independent gates so each consumer can wait on
// what it needs:
//   $swReady  — droid SharedWorker booted, window.kbve.ws callable
//   $idbReady — AuthBridge IDB storage proven readable
//   $bootReady — both true; gates WS connect. Signing in needs neither.
export const $swReady = atom<boolean>(false);
export const $idbReady = atom<boolean>(false);
export const $bootError = atom<string>('');
export const $bootReady = computed(
	[$swReady, $idbReady],
	(sw, idb) => sw && idb,
);

export type { OAuthProvider } from '../../auth/providers';

export const PROVIDERS = ALL_PROVIDERS.map((id) => ({
	id,
	label: AUTH_PROVIDERS[id].label,
}));

export function decodeJwtUsername(token: string): string | null {
	const parts = token.split('.');
	if (parts.length < 2) return null;
	try {
		const padded = parts[1].replace(/-/g, '+').replace(/_/g, '/');
		const padLen = padded.length + ((4 - (padded.length % 4)) % 4);
		const payload = JSON.parse(atob(padded.padEnd(padLen, '=')));
		const value = payload?.kbve_username;
		return typeof value === 'string' && value.trim().length > 0
			? value
			: null;
	} catch {
		return null;
	}
}

const SESSION_DEADLINE_MS = 10_000;

let booted = false;
let booting: Promise<void> | null = null;

export async function bootAuth(): Promise<void> {
	if (booted) return;
	if (booting) return booting;

	booting = (async () => {
		try {
			const host = await whenChatHost();

			// Phase 1: SharedWorker + Supabase gateway init.
			// The host boot parallel-awaits droid() + initSupa() and only
			// resolves when window.kbve.ws is attached and the supa
			// gateway is registered. Setting $swReady AFTER this gives
			// consumers a hard signal that the WS bridge is callable.
			// A worker that never starts costs the socket, not the session.
			try {
				await host.boot();
				$swReady.set(true);
			} catch (err: any) {
				console.error('[chat] Boot failed:', err);
				$bootError.set(err?.message ?? String(err));
			}

			const applyToken = (next: string) => {
				$authToken.set(next);
				$authState.set(
					decodeJwtUsername(next) ? 'auth' : 'no-username',
				);
			};

			// Phase 2: IDB-backed session read. If this resolves at all
			// (session or null), IDB is proven reachable.
			const session = await withDeadline(
				host.authBridge.getSession(),
				SESSION_DEADLINE_MS,
			);
			$idbReady.set(true);
			if (session?.access_token) {
				const meta = session.user?.user_metadata ?? {};
				const avatar =
					meta.avatar_url ||
					meta.picture ||
					meta.profile_image_url ||
					'';
				if (avatar) $avatarUrl.set(avatar);
				applyToken(session.access_token);
				booted = true;
				return;
			}

			const { getSharedToken } = await import('../../auth/cross-domain');
			const sharedToken = getSharedToken();
			if (sharedToken) {
				applyToken(sharedToken);
				booted = true;
				return;
			}

			$authState.set('anon');
			booted = true;
		} catch (err: any) {
			console.error('[chat] Session read failed:', err);
			$bootError.set(err?.message ?? String(err));
			$authState.set('anon');
			booted = true;
		} finally {
			booting = null;
		}
	})();

	return booting;
}

/** The token usable now: the one read at boot runs out within the hour. */
export async function freshToken(): Promise<string> {
	try {
		const host = await whenChatHost();
		const session = await withDeadline(host.authBridge.getSession());
		if (session?.access_token) $authToken.set(session.access_token);
	} catch (err) {
		console.warn('[chat] session refresh failed', err);
	}
	return $authToken.get();
}

export async function refreshAuth(): Promise<AuthState> {
	try {
		const host = await whenChatHost();
		const session = await host.authBridge.refreshSession();
		if (!session?.access_token) {
			const { getSharedToken } = await import('../../auth/cross-domain');
			const sharedToken = getSharedToken();
			if (sharedToken) {
				$authToken.set(sharedToken);
				const state = decodeJwtUsername(sharedToken)
					? 'auth'
					: 'no-username';
				$authState.set(state);
				return state;
			}
			$authState.set('anon');
			return 'anon';
		}
		const meta = session.user?.user_metadata ?? {};
		const avatar =
			meta.avatar_url || meta.picture || meta.profile_image_url || '';
		if (avatar) $avatarUrl.set(avatar);
		$authToken.set(session.access_token);
		const state = decodeJwtUsername(session.access_token)
			? 'auth'
			: 'no-username';
		$authState.set(state);
		return state;
	} catch (err: any) {
		console.error('[chat] refreshAuth failed:', err);
		return $authState.get();
	}
}

export async function setUsername(
	username: string,
	token: string,
): Promise<{ ok: true } | { ok: false; error: string }> {
	const trimmed = username.trim().toLowerCase();
	try {
		const res = await fetch(`${getChatApiBase()}/api/v1/profile/username`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				Authorization: `Bearer ${token}`,
			},
			body: JSON.stringify({ username: trimmed } satisfies SetUsernameRequest),
		});
		if (!res.ok) {
			const body = await res.json().catch(() => ({}));
			return {
				ok: false,
				error: body?.message || body?.error || `HTTP ${res.status}`,
			};
		}
		return { ok: true };
	} catch (err: any) {
		return {
			ok: false,
			error: err?.message ?? 'Network error',
		};
	}
}
