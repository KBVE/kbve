import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { announceSessionEnded, storedSessionId } from '@kbve/droid/session-ended';
import { IDBStorage } from './IDBStorage';
import { withDeadline } from './deadline';
import { detachable } from './detachable';
import { setSharedToken, clearSharedToken } from './cross-domain';
import { takeTokenFromUrl } from './takeTokenFromUrl';

import type { OAuthProvider } from './providers';

export type { OAuthProvider };

const DEFAULT_CALLBACK = '/auth/callback';

const PENDING_PROVIDER_KEY = 'kbve:oauth:provider';
const providerTokenKey = (p: OAuthProvider) => `kbve:oauth:token:${p}`;

export interface AuthBridgeOptions {
	scopes?: Partial<Record<OAuthProvider, string>>;
}

type StoreName = 'localStorage' | 'sessionStorage';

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

	private get storageKey(): string {
		return `sb-${new URL(this.url).hostname.split('.')[0]}-auth-token`;
	}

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
		if (data.session?.access_token) {
			setSharedToken(data.session.access_token);
		}
		this._sealed = true;
		return data.session;
	}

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

	private keepProviderToken(token: string | null) {
		const pending = storageGet('sessionStorage', PENDING_PROVIDER_KEY);
		storageSet('sessionStorage', PENDING_PROVIDER_KEY, null);
		if (!token || !pending || !(pending in this.scopes)) return;
		storageSet('localStorage', providerTokenKey(pending as OAuthProvider), token);
	}

	getProviderToken(provider: OAuthProvider): string | null {
		return storageGet('localStorage', providerTokenKey(provider));
	}

	clearProviderToken(provider: OAuthProvider): void {
		storageSet('localStorage', providerTokenKey(provider), null);
	}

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

	async destroy() {
		try {
			await withDeadline(this.storage.clearAll());
		} catch {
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
