import {
	$auth,
	DroidEvents,
	AuthPresets,
	applyStaffFlagFromCache,
	setStaffPermsCache,
	type SupabaseGateway,
} from '@kbve/droid';
import type { AuthBridge } from './AuthBridge';
import { registerSupabaseGateway } from './registry';

let _booted = false;
let _healthInterval: ReturnType<typeof setInterval> | null = null;
const HEALTH_CHECK_MS = 5 * 60 * 1000;

function isSessionExpired(session: any): boolean {
	if (!session?.expires_at) return false;
	const expiresMs = session.expires_at * 1000;
	const bufferMs = 30_000;
	return Date.now() >= expiresMs - bufferMs;
}

function pushSession(session: any) {
	if (!session?.user) {
		$auth.set({
			tone: 'anon',
			flags: AuthPresets.GUEST,
			name: '',
			username: undefined,
			avatar: undefined,
			id: '',
			error: undefined,
		});
		return;
	}
	const u = session.user;
	const currentUsername = $auth.get().username;
	const currentFlags = $auth.get().flags;
	$auth.set({
		tone: 'auth',
		flags:
			currentFlags > AuthPresets.USER ? currentFlags : AuthPresets.USER,
		name:
			u.user_metadata?.full_name ||
			u.user_metadata?.name ||
			u.email?.split('@')[0] ||
			'User',
		username: currentUsername,
		avatar:
			u.user_metadata?.avatar_url ||
			u.user_metadata?.picture ||
			undefined,
		id: u.id ?? '',
		error: undefined,
	});
}

export async function bootAuth(
	gateway: SupabaseGateway,
	bridge?: AuthBridge,
	stillStored?: () => Promise<boolean>,
): Promise<void> {
	registerSupabaseGateway(gateway);
	if (_booted) return;
	_booted = true;

	try {
		const bridgeFastPath: Promise<any> = bridge
			? bridge
					.getSession()
					.catch(() => null)
					.then((s: any) =>
						s?.user && !isSessionExpired(s) ? s : null,
					)
			: Promise.resolve(null);

		const gatewaySlowPath: Promise<any> = gateway
			.getSession()
			.catch(() => null)
			.then(async (s: any) => {
				if (s?.session && isSessionExpired(s.session)) {
					console.log('[bootAuth] Session expired, forcing refresh');
					const retry = await gateway.getSession().catch(() => null);
					return retry?.session ?? null;
				}
				return s?.session ?? null;
			});

		const fastSession = await bridgeFastPath;
		if (fastSession) {
			pushSession(fastSession);
		}

		const slowSession = await gatewaySlowPath;
		if (slowSession) {
			pushSession(slowSession);
		} else if (!fastSession) {
			pushSession(null);
		}

		gateway.on('auth', (msg: any) => {
			const sess = msg.session ?? null;
			if (sess && isSessionExpired(sess)) {
				console.log(
					'[bootAuth] Received expired session from gateway, ignoring',
				);
				return;
			}
			pushSession(sess);
		});

		if (_healthInterval) clearInterval(_healthInterval);
		_healthInterval = setInterval(async () => {
			if ($auth.get().tone !== 'auth') return;
			try {
				const check = await gateway.getSession().catch(() => null);
				if (!check?.session || isSessionExpired(check.session)) {
					if (await stillStored?.()) return;
					console.log(
						'[bootAuth] Health check: session expired, resetting to anon',
					);
					pushSession(null);
				}
			} catch {
			}
		}, HEALTH_CHECK_MS);

		const state = $auth.get();
		DroidEvents.emit('auth-ready', {
			timestamp: Date.now(),
			tone: state.tone === 'auth' ? 'auth' : 'anon',
			name: state.name || undefined,
		});
	} catch (e: any) {
		const message = e?.message ?? 'Failed to initialize auth';
		console.warn('[bootAuth] Auth failed, falling back to guest:', message);
		$auth.set({
			tone: 'anon',
			flags: AuthPresets.GUEST,
			name: '',
			username: undefined,
			avatar: undefined,
			id: '',
			error: undefined,
		});
		DroidEvents.emit('auth-error', {
			timestamp: Date.now(),
			message,
		});
	}
}

const STAFF_TOKEN_ATTEMPTS = 6;
const STAFF_TOKEN_DELAY_MS = 300;

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

async function waitForAccessToken(
	gateway: SupabaseGateway,
): Promise<string | null> {
	for (let attempt = 0; attempt < STAFF_TOKEN_ATTEMPTS; attempt++) {
		const session = await gateway.getSession().catch(() => null);
		const token = session?.session?.access_token;
		if (token) return token;
		if (attempt < STAFF_TOKEN_ATTEMPTS - 1) {
			await sleep(STAFF_TOKEN_DELAY_MS);
		}
	}
	return null;
}

export async function resolveStaffFlag(
	gateway: SupabaseGateway,
	supabaseUrl: string,
	supabaseAnonKey: string,
): Promise<void> {
	const state = $auth.get();
	if (state.tone !== 'auth' || !state.id) return;
	const userId = state.id;

	applyStaffFlagFromCache(userId);

	try {
		const token = await waitForAccessToken(gateway);
		if (!token) {
			console.warn('[resolveStaffFlag] No access token available');
			return;
		}

		const res = await fetch(
			`${supabaseUrl}/rest/v1/rpc/staff_permissions`,
			{
				method: 'POST',
				headers: {
					Authorization: `Bearer ${token}`,
					'Content-Type': 'application/json',
					apikey: supabaseAnonKey,
				},
				body: '{}',
			},
		);

		if (!res.ok) {
			console.warn('[resolveStaffFlag] RPC failed:', res.status);
			return;
		}

		const permissions = await res.json();
		if (typeof permissions === 'number') {
			setStaffPermsCache(userId, permissions);
			if (permissions > 0) {
				console.log(
					'[resolveStaffFlag] Staff permissions resolved:',
					permissions,
				);
				const current = $auth.get();
				if (current.tone === 'auth' && current.id === userId) {
					$auth.set({
						...current,
						flags: AuthPresets.STAFF,
					});
				}
			}
		}
	} catch {
	}
}
