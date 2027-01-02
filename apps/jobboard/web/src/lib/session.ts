import { useSyncExternalStore } from 'react';
import { AuthBridge, type OAuthProvider } from '@kbve/astro/auth/AuthBridge';
import { isDeadLink, newLinkHref } from '@kbve/astro/auth/confirmLink';
import { bootAuth } from '@kbve/astro/auth/bootAuth';
import { signOutSite } from '@kbve/astro/auth/signOutSite';
import {
	$auth,
	AuthPresets,
	SupabaseGateway,
	clearStaffPermsCache,
	resetAuth,
} from '@kbve/droid';

export const SUPABASE_URL = `${window.location.origin}/supabase`;
export const KBVE_API_URL = `${window.location.origin}/kbveapi`;
const OAUTH_URL = 'https://supabase.kbve.com';
export const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';
export const HCAPTCHA_SITE_KEY = 'e19cf4a6-2168-49a2-88fe-716e97569e88';

export const authBridge = new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY, '/login');
const oauthBridge = new AuthBridge(OAUTH_URL, SUPABASE_ANON_KEY, '/login');

let gateway: SupabaseGateway | null = null;
let booting: Promise<void> | null = null;

function isAuthRedirect(): boolean {
	const { hash, search } = window.location;
	return /access_token=|error_description=/.test(hash + search);
}

export function initAuth(): Promise<void> {
	if (booting) return booting;
	booting = (async () => {
		if (isDeadLink(window.location.hash)) {
			window.location.replace(newLinkHref('jobs'));
			return;
		}
		if (isAuthRedirect()) {
			const session = await authBridge.handleCallback().catch(() => null);
			window.history.replaceState(
				window.history.state,
				'',
				window.location.pathname,
			);
			if (session) adoptSession(session);
		}
		gateway = new SupabaseGateway();
		await gateway.init(SUPABASE_URL, SUPABASE_ANON_KEY);
		await bootAuth(gateway, authBridge);
	})().catch(async (e) => {
		booting = null;
		const session = await authBridge.getSession().catch(() => null);
		if (session) adoptSession(session);
		else if ($auth.get().tone === 'loading') resetAuth();
		throw e;
	});
	return booting;
}

export async function accessToken(): Promise<string | null> {
	const fromGateway = await gateway
		?.getSession()
		.then((s) => s.session?.access_token ?? null)
		.catch(() => null);
	if (fromGateway) return fromGateway;
	try {
		return (await authBridge.getSession())?.access_token ?? null;
	} catch {
		return null;
	}
}

interface SessionLike {
	access_token?: string;
	user?: {
		id?: string;
		email?: string;
		user_metadata?: Record<string, unknown>;
	} | null;
}

export function adoptSession(session: SessionLike | null | undefined): void {
	const u = session?.user;
	if (!u?.id) return;
	const meta = u.user_metadata ?? {};
	const str = (v: unknown) => (typeof v === 'string' && v ? v : undefined);
	const current = $auth.get();
	$auth.set({
		tone: 'auth',
		flags:
			current.id === u.id && current.flags > AuthPresets.USER
				? current.flags
				: AuthPresets.USER,
		name:
			str(meta['full_name']) ??
			str(meta['name']) ??
			u.email?.split('@')[0] ??
			'User',
		username: current.id === u.id ? current.username : undefined,
		avatar: str(meta['avatar_url']) ?? str(meta['picture']),
		id: u.id,
		error: undefined,
	});
	if (session?.access_token) setClaims(u.id, session.access_token);
}

export async function signInWithOAuth(provider: OAuthProvider): Promise<void> {
	await oauthBridge.signInWithOAuth(provider);
}

export async function signOut(): Promise<void> {
	await signOutSite(authBridge, gateway);
	clearStaffPermsCache();
	resetAuth();
	claims = EMPTY;
	emit();
}

export interface Claims {
	userId: string;
	email: string | null;
	username: string | null;
}

const EMPTY: Claims = { userId: '', email: null, username: null };
let claims: Claims = EMPTY;
const listeners = new Set<() => void>();

function emit() {
	for (const l of listeners) l();
}

function decode(token: string): Record<string, unknown> | null {
	try {
		const payload = token.split('.')[1];
		if (!payload) return null;
		return JSON.parse(
			atob(payload.replace(/-/g, '+').replace(/_/g, '/')),
		) as Record<string, unknown>;
	} catch {
		return null;
	}
}

function setClaims(userId: string, token: string) {
	const c = decode(token);
	if (!c || c['sub'] !== userId) return;
	const next: Claims = {
		userId,
		email: typeof c['email'] === 'string' ? c['email'] : null,
		username:
			typeof c['kbve_username'] === 'string' && c['kbve_username']
				? c['kbve_username']
				: null,
	};
	if (
		next.userId === claims.userId &&
		next.email === claims.email &&
		next.username === claims.username
	)
		return;
	claims = next;
	emit();
}

export async function refreshClaims(refresh = false): Promise<void> {
	const { tone, id } = $auth.get();
	if (tone !== 'auth' || !id) {
		if (claims !== EMPTY) {
			claims = EMPTY;
			emit();
		}
		return;
	}
	for (let attempt = 0; attempt < 10; attempt++) {
		const token = refresh
			? ((await authBridge.refreshSession())?.access_token ?? null)
			: await accessToken();
		if (token) return setClaims(id, token);
		if ($auth.get().id !== id) return;
		await new Promise((r) => setTimeout(r, 500));
	}
}

$auth.subscribe((s) => {
	if (s.tone === 'auth' && s.id !== claims.userId) void refreshClaims();
	else if (s.tone !== 'auth' && claims !== EMPTY) void refreshClaims();
});

export function useClaims(): Claims {
	return useSyncExternalStore(
		(cb) => {
			listeners.add(cb);
			return () => listeners.delete(cb);
		},
		() => claims,
	);
}
