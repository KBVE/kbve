import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { announceSessionEnded, storedSessionId } from '@kbve/droid/session-ended';
import { IDBStorage } from './IDBStorage';
import { withDeadline } from './deadline';
import { detachable } from './detachable';
import { setSharedToken, clearSharedToken } from './cross-domain';
import { takeTokenFromUrl } from './takeTokenFromUrl';

import type { OAuthProvider } from './providers';

export type { OAuthProvider };

/** The path a provider sends a player back to, when nobody says otherwise. */
const DEFAULT_CALLBACK = '/auth/callback';

/** Which provider the redirect left for, so the callback knows whose token it holds. */
const PENDING_PROVIDER_KEY = 'kbve:oauth:provider';
const providerTokenKey = (p: OAuthProvider) => `kbve:oauth:token:${p}`;

export interface AuthBridgeOptions {
	/**
	 * Extra OAuth scopes per provider. A provider named here also has its
	 * access token kept at the callback: Supabase drops `provider_token` on
	 * its first refresh, so the callback is the one moment it can be read.
	 */
	scopes?: Partial<Record<OAuthProvider, string>>;
}

type StoreName = 'localStorage' | 'sessionStorage';

// By name: with site data blocked, merely reading the global throws, and that
// must land inside these guards rather than in the caller's sign-in.
function storageGet(store: StoreName, key: string): string | null {
	try {
		return globalThis[store]?.getItem(key) ?? null;
	} catch {
		return null;
	}
}

function storageSet(store: StoreName, key: string, value: string | null) {
	try {
		if (value === null) globalThis[store]?.removeItem(key);
		else globalThis[store]?.setItem(key, value);
	} catch {
		// Blocked storage costs the token, not the sign-in.
	}
}

export class AuthBridge {
	private client: SupabaseClient | null = null;
	private detachClient: () => void = () => {};
	private storage = new IDBStorage();
	private url: string;
	private anonKey: string;
	private callbackPath: string;
	private _sealed = false;
	private scopes: Partial<Record<OAuthProvider, string>>;

	/**
	 * `callbackPath` is a same-origin path, and a site is free to be strict
	 * about its shape. One built with `trailingSlash: 'always'` has no route
	 * at `/auth/callback`: the file is `/auth/callback/index.html`, its dev
	 * server answers the bare path with a 404 and its host with a 301. A
	 * redirect costs a round trip everywhere else, but this is the one URL
	 * nobody can retype, because the fragment on it is the session -- so the
	 * site that wants the slash asks for it here.
	 *
	 * Whatever is passed must also be listed in the project's Supabase
	 * redirect allowlist, which matches the URL as written.
	 */
	constructor(
		url: string,
		anonKey: string,
		callbackPath = DEFAULT_CALLBACK,
		options: AuthBridgeOptions = {},
	) {
		this.url = url;
		this.anonKey = anonKey;
		this.callbackPath = callbackPath;
		this.scopes = options.scopes ?? {};
	}

	/** Where supabase-js keeps the session of `url` by default. */
	private get storageKey(): string {
		return `sb-${new URL(this.url).hostname.split('.')[0]}-auth-token`;
	}

	/**
	 * Whose session is stored, or null for nobody's: known also while offline or with a renewal
	 * due. Rejects when the store cannot be read, which is no sign-out.
	 */
	async storedUserId(): Promise<string | null> {
		const stored = await this.storage.read(this.storageKey);
		if (!stored) return null;
		const id = JSON.parse(stored)?.user?.id;
		if (typeof id !== 'string' || !id) throw new Error('the stored session names nobody');
		return id;
	}

	private ensureClient(): SupabaseClient {
		if (this.client) return this.client;

		const { storage, detach } = detachable(this.storage);
		this.detachClient = () => {
			detach();
			this.client = null;
		};

		// After handleCallback() seeds the session, the bridge is sealed.
		// autoRefreshToken is disabled post-seal so only the SharedWorker
		// owns token refresh writes — prevents IDB contention.
		this.client = createClient(this.url, this.anonKey, {
			auth: {
				storage,
				persistSession: true,
				autoRefreshToken: !this._sealed,
				detectSessionInUrl: takeTokenFromUrl,
			},
		});

		return this.client;
	}

	async signInWithOAuth(provider: OAuthProvider) {
		const client = this.ensureClient();
		const scopes = this.scopes[provider];
		if (scopes) storageSet('sessionStorage', PENDING_PROVIDER_KEY, provider);
		const { data, error } = await client.auth.signInWithOAuth({
			provider,
			options: {
				redirectTo: `${window.location.origin}${this.callbackPath}`,
				skipBrowserRedirect: false,
				...(scopes ? { scopes } : {}),
			},
		});
		if (error) throw error;
		return data;
	}

	async handleCallback() {
		const client = this.ensureClient();
		const { data, error } = await client.auth.getSession();
		if (error) throw error;
		this.keepProviderToken(data.session?.provider_token ?? null);
		// Set shared cookie so other *.kbve.com subdomains can detect the session
		if (data.session?.access_token) {
			setSharedToken(data.session.access_token);
		}
		// Seal after callback — SharedWorker now owns token refresh
		this._sealed = true;
		return data.session;
	}

	/** GoTrue enforces captcha on password flows, so both take an hCaptcha token. */
	async signInWithPassword(params: { email: string; password: string; captchaToken: string }) {
		const client = this.ensureClient();
		const { data, error } = await client.auth.signInWithPassword({
			email: params.email,
			password: params.password,
			options: { captchaToken: params.captchaToken },
		});
		if (error) throw error;
		if (data.session?.access_token) setSharedToken(data.session.access_token);
		this._sealed = true;
		return data.session;
	}

	/** `username` rides in user_metadata for the profile hook to claim once the email is confirmed. */
	async signUpWithPassword(params: {
		email: string;
		password: string;
		captchaToken: string;
		username?: string;
	}) {
		const client = this.ensureClient();
		const { data, error } = await client.auth.signUp({
			email: params.email,
			password: params.password,
			options: {
				captchaToken: params.captchaToken,
				emailRedirectTo: `${window.location.origin}${this.callbackPath}`,
				data: params.username ? { username: params.username } : undefined,
			},
		});
		if (error) throw error;
		return data;
	}

	/**
	 * Kept only for the provider this site asked scopes of, and only when the
	 * redirect said it left for that provider: `app_metadata.provider` names
	 * the first identity ever linked, not the one just used.
	 */
	private keepProviderToken(token: string | null) {
		const pending = storageGet('sessionStorage', PENDING_PROVIDER_KEY);
		storageSet('sessionStorage', PENDING_PROVIDER_KEY, null);
		if (!token || !pending || !(pending in this.scopes)) return;
		storageSet('localStorage', providerTokenKey(pending as OAuthProvider), token);
	}

	/** The provider's access token from the last sign-in with it, if one was kept. */
	getProviderToken(provider: OAuthProvider): string | null {
		return storageGet('localStorage', providerTokenKey(provider));
	}

	/** For a token the provider has refused: the next sign-in keeps a fresh one. */
	clearProviderToken(provider: OAuthProvider): void {
		storageSet('localStorage', providerTokenKey(provider), null);
	}

	/** Rejects when the server was not told, but the local session is gone either way. */
	async signOut() {
		for (const p of Object.keys(this.scopes) as OAuthProvider[]) {
			this.clearProviderToken(p);
		}
		const client = this.ensureClient();
		let ended: string | null = null;
		const leave = async () => {
			ended = storedSessionId(await this.storage.getItem(this.storageKey));
			return client.auth.signOut();
		};
		try {
			const { error } = await withDeadline(leave());
			if (error) throw error;
		} catch (error) {
			this.detachClient();
			await withDeadline(this.storage.clearAll()).catch(() => {});
			throw error;
		} finally {
			clearSharedToken();
			announceSessionEnded(ended);
		}
	}

	/**
	 * Full cleanup: clear all auth data from IndexedDB and close the connection.
	 * Call this during logout to avoid blocking `deleteDatabase` from other tabs.
	 */
	async destroy() {
		try {
			await withDeadline(this.storage.clearAll());
		} catch {
			// best-effort
		}
		this.storage.close();
		this.client = null;
	}

	async refreshSession() {
		const client = this.ensureClient();
		const { data, error } = await client.auth.refreshSession();
		if (error || !data.session) return null;
		setSharedToken(data.session.access_token);
		return data.session;
	}

	async getSession(refreshBufferSec = 30) {
		const client = this.ensureClient();
		const { data, error } = await client.auth.getSession();
		if (error) throw error;

		const session = data.session;
		if (!session) return null;

		const nowSec = Math.floor(Date.now() / 1000);
		const expiresAt = session.expires_at ?? 0;
		const isStale = expiresAt > 0 && expiresAt - nowSec <= refreshBufferSec;
		if (!isStale) return session;

		const { data: refreshed, error: refreshError } =
			await client.auth.refreshSession();
		if (refreshError || !refreshed.session) return null;

		setSharedToken(refreshed.session.access_token);
		return refreshed.session;
	}
}
