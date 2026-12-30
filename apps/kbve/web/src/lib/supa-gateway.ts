// src/lib/supa-gateway.ts
// Unified Supabase gateway — powered by @kbve/droid. Reach it through
// lib/supa.ts, which keeps this module (supabase-js, the worker pool, the droid
// and astro barrels) off pages that never need a session.
import {
	$auth,
	$profileCache,
	fetchAndCacheProfile,
	SupabaseGateway,
} from '@kbve/droid';
import { bootAuth, resolveStaffFlag } from '@kbve/astro';
import { migrateAuthStorage } from './storage-migration';
import { SUPABASE_URL, SUPABASE_ANON_KEY, loadedGateway } from './supa-config';
import { DASH_PROXY_BASE } from './dashProxyBase';

let _gateway: SupabaseGateway | null = null;
let _initPromise: Promise<void> | null = null;

const INIT_TIMEOUT_MS = 10_000;
const AUTO_RECOVER_STAMP = 'kbve_supa_auto_recovered_at';
const AUTO_RECOVER_COOLDOWN_MS = 60_000;

function ensureClient(): SupabaseGateway {
	if (typeof window === 'undefined') {
		throw new Error('Supabase is client-only');
	}
	if (!_gateway) {
		_gateway = new SupabaseGateway();
		loadedGateway.current = _gateway;
	}
	return _gateway;
}

async function autoRecoverStaleClient(): Promise<void> {
	if (typeof window === 'undefined') return;

	const now = Date.now();
	let last = 0;
	try {
		const raw = localStorage.getItem(AUTO_RECOVER_STAMP);
		if (raw) last = Number.parseInt(raw, 10) || 0;
	} catch {}

	if (now - last < AUTO_RECOVER_COOLDOWN_MS) {
		console.warn('[Supabase] init timed out, recovery throttled.');
		return;
	}

	console.warn('[Supabase] init timed out — clearing caches + reloading.');

	try {
		localStorage.setItem(AUTO_RECOVER_STAMP, String(now));
	} catch {}

	try {
		if ('caches' in window) {
			const keys = await caches.keys();
			await Promise.all(keys.map((k) => caches.delete(k)));
		}
		if ('serviceWorker' in navigator) {
			const regs = await navigator.serviceWorker.getRegistrations();
			await Promise.all(regs.map((r) => r.unregister()));
		}
	} catch (err) {
		console.warn('[Supabase] cache clear failed (continuing):', err);
	}
	window.location.reload();
}

// resolveStaffFlag early-returns unless $auth.tone === 'auth', and on a cold
// load the worker session often hydrates after bootAuth resolves — a single
// fire-and-forget call at boot silently never resolves staff. Subscribe and
// re-kick once per authenticated user id instead.
let _staffResolvedForId: string | null = null;

function watchStaffFlag(gateway: SupabaseGateway): void {
	const kick = () => {
		const { tone, id } = $auth.get();
		if (tone !== 'auth' || !id) return;
		if (_staffResolvedForId === id) return;
		_staffResolvedForId = id;
		void resolveStaffFlag(gateway, SUPABASE_URL, SUPABASE_ANON_KEY);
	};
	kick();
	$auth.subscribe(kick);
}

// bootAuth leaves username for a profile fetch that nothing made, so the
// account page linked to / and the session hint in Head never had a cache to
// read; the cached name paints first, the fetch corrects it.
let _profileFetchedForId: string | null = null;

function setUsername(id: string, username: string | undefined): void {
	const cur = $auth.get();
	if (!username || cur.tone !== 'auth' || cur.id !== id) return;
	if (cur.username !== username) $auth.set({ ...cur, username });
}

function watchProfile(gateway: SupabaseGateway): void {
	const kick = () => {
		const { tone, id } = $auth.get();
		if (tone !== 'auth' || !id) return;
		const cached = $profileCache.get();
		if (cached?.user_id === id) setUsername(id, cached.profile.username);
		if (_profileFetchedForId === id) return;
		_profileFetchedForId = id;
		void (async () => {
			const token = (await gateway.getSession().catch(() => null))?.session
				?.access_token;
			if (!token) {
				_profileFetchedForId = null;
				return;
			}
			const profile = await fetchAndCacheProfile({
				token,
				apiBase: DASH_PROXY_BASE,
			}).catch(() => null);
			if (profile) setUsername(profile.user_id, profile.username);
		})();
	};
	kick();
	$auth.subscribe(kick);
}

/** Call once early (e.g. in a provider) or on-demand anywhere */
export function initSupa(options?: Record<string, unknown>): Promise<void> {
	if (_initPromise) return _initPromise;

	const gateway = ensureClient();
	_initPromise = (async () => {
		await migrateAuthStorage();
		console.log(`[Supabase] Using ${gateway.getStrategyDescription()}`);

		try {
			await gateway.init(SUPABASE_URL, SUPABASE_ANON_KEY, options);
		} catch (err) {
			console.warn(
				'[Supabase] Gateway init failed in both worker and direct modes — falling back to localStorage-seeded auth only.',
				err,
			);
			void autoRecoverStaleClient();
			throw err;
		}

		await bootAuth(gateway);

		watchStaffFlag(gateway);
		watchProfile(gateway);
	})()
		.then(() => {})
		.catch((e) => {
			_initPromise = null;
			throw e;
		});

	return _initPromise;
}

/** Get the gateway instance (make sure you called initSupa() somewhere first) */
export function getSupa(): SupabaseGateway {
	return ensureClient();
}
