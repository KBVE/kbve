// src/components/auth/AuthBridge.ts
import { hereAsNext } from './gateBounce';
import type { OAuthProvider } from './authPage';
import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { requestNewLink, requestReset, type ConfirmSite } from '@kbve/astro/auth/confirmLink';
import { withDeadline } from '@kbve/astro/auth/deadline';
import { detachable } from '@kbve/astro/auth/detachable';
import { takeTokenFromUrl } from '@kbve/astro/auth/takeTokenFromUrl';
import {
	AUTH_STORAGE_KEY,
	SUPABASE_URL,
	SUPABASE_ANON_KEY,
} from '@/lib/supa-config';
import { announceSessionEnded, storedSessionId } from '@kbve/droid/session-ended';
import { IDBStorage } from '@/lib/storage';

const DISCORD_OAUTH_SCOPES = 'identify email guilds';
const DISCORD_PROVIDER_TOKEN_KEY = 'kbve_discord_provider_token';
const DISCORD_PROVIDER_TOKEN_AT_KEY = 'kbve_discord_provider_token_captured_at';

function safeLocalGet(key: string): string | null {
	if (typeof window === 'undefined') return null;
	try {
		return window.localStorage.getItem(key);
	} catch {
		return null;
	}
}

function safeLocalSet(key: string, value: string): void {
	if (typeof window === 'undefined') return;
	try {
		window.localStorage.setItem(key, value);
	} catch {
		// quota / private mode — non-fatal
	}
}

function safeLocalRemove(key: string): void {
	if (typeof window === 'undefined') return;
	try {
		window.localStorage.removeItem(key);
	} catch {
		// non-fatal
	}
}

/**
 * AuthBridge handles OAuth flows in the main window context.
 * After OAuth completes, it syncs the session with the SharedWorker via IndexedDB.
 */
class AuthBridge {
	private client: SupabaseClient | null = null;
	private detachClient: () => void = () => {};
	private storage = new IDBStorage(); // Same storage as SharedWorker

	/**
	 * Initialize the window-based Supabase client for OAuth
	 */
	private ensureClient(): SupabaseClient {
		if (this.client) return this.client;

		const { storage, detach } = detachable(this.storage);
		this.detachClient = () => {
			detach();
			this.client = null;
		};

		// Use the SAME IndexedDB storage as the SharedWorker
		// This ensures session is automatically shared between window and worker
		this.client = createClient(SUPABASE_URL, SUPABASE_ANON_KEY, {
			auth: {
				storage, // Critical: same storage as worker!
				persistSession: true,
				autoRefreshToken: false,
				detectSessionInUrl: takeTokenFromUrl,
			},
		});

		return this.client;
	}

	/**
	 * Initiate OAuth sign-in with a provider
	 */
	async signInWithOAuth(
		provider: OAuthProvider,
		gateRedirect?: string | null,
		/** Left out, it is the page the sign-in starts from. */
		next: string | null = hereAsNext(),
	) {
		const client = this.ensureClient();

		const params = new URLSearchParams();
		if (gateRedirect) params.set('redirect_to', gateRedirect);
		if (next) params.set('next', next);
		const query = params.toString();
		const callback = `${window.location.origin}/auth/callback${query ? `?${query}` : ''}`;

		const { data, error } = await client.auth.signInWithOAuth({
			provider,
			options: {
				redirectTo: callback,
				skipBrowserRedirect: false,
				scopes:
					provider === 'discord' ? DISCORD_OAUTH_SCOPES : undefined,
			},
		});

		if (error) throw error;
		return data;
	}

	/**
	 * Handle OAuth callback after redirect
	 * Call this on your callback page
	 */
	async handleCallback() {
		const client = this.ensureClient();

		// Exchange the code in the URL for a session
		const { data, error } = await client.auth.getSession();

		if (error) throw error;

		// Supabase clears OAuth provider_token from session on auto-refresh,
		// so stash it now while it's still attached. The agents dashboard
		// reads this fallback for verifyGuildOwnership / Discord API calls.
		const session = data.session as {
			provider_token?: string | null;
			user?: { app_metadata?: { provider?: string } | null } | null;
		} | null;
		const providerToken = session?.provider_token ?? null;
		const provider = session?.user?.app_metadata?.provider ?? null;
		if (providerToken && provider === 'discord') {
			safeLocalSet(DISCORD_PROVIDER_TOKEN_KEY, providerToken);
			safeLocalSet(DISCORD_PROVIDER_TOKEN_AT_KEY, String(Date.now()));
		}

		return data.session;
	}

	/** Returns the Discord OAuth access token captured during the last callback. */
	getDiscordProviderToken(): string | null {
		return safeLocalGet(DISCORD_PROVIDER_TOKEN_KEY);
	}

	clearDiscordProviderToken(): void {
		safeLocalRemove(DISCORD_PROVIDER_TOKEN_KEY);
		safeLocalRemove(DISCORD_PROVIDER_TOKEN_AT_KEY);
	}

	/**
	 * Sign out (both window and worker will be notified). Rejects when the
	 * server was not told, but the local session is gone either way.
	 */
	async signOut() {
		const client = this.ensureClient();
		this.clearDiscordProviderToken();
		const ended = storedSessionId(
			await this.storage.getItem(AUTH_STORAGE_KEY),
		);
		try {
			const { error } = await withDeadline(client.auth.signOut());
			if (error) throw error;
		} catch (error) {
			this.detachClient();
			await this.storage.clearAll();
			throw error;
		} finally {
			announceSessionEnded(ended);
		}
	}

	/**
	 * Full cleanup: clear all auth data from IndexedDB and close the connection.
	 * Call this during logout to avoid blocking deleteDatabase from other tabs.
	 */
	async destroy() {
		this.clearDiscordProviderToken();
		try {
			await this.storage.clearAll();
		} catch {
			// best-effort
		}
		this.storage.close();
		this.client = null;
	}

	/**
	 * Get current session from window client
	 */
	async getSession() {
		const client = this.ensureClient();
		const { data, error } = await client.auth.getSession();
		if (error) throw error;
		return data.session;
	}

	/**
	 * Force a refresh of the access token. Re-runs the GoTrue
	 * custom_access_token_hook so claims like owned_guilds pick up
	 * fresh values from profile.discord_bootstrap_cache.
	 */
	async refreshSession() {
		const client = this.ensureClient();
		const { data, error } = await client.auth.refreshSession();
		if (error) throw error;
		return data.session;
	}

	/**
	 * Email + password sign-up. Requires an hCaptcha token (GoTrue enforces
	 * captcha on password flows). `username` is stashed in user_metadata for
	 * the profile hook to pick up after email confirmation.
	 */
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
				emailRedirectTo: `${window.location.origin}/auth/callback`,
				data: params.username
					? { username: params.username }
					: undefined,
			},
		});
		if (error) throw error;
		return data;
	}

	/**
	 * Email + password sign-in. Requires an hCaptcha token.
	 */
	async signInWithPassword(params: {
		email: string;
		password: string;
		captchaToken: string;
	}) {
		const client = this.ensureClient();
		const { data, error } = await client.auth.signInWithPassword({
			email: params.email,
			password: params.password,
			options: { captchaToken: params.captchaToken },
		});
		if (error) throw error;
		return data;
	}

	/** Asks for a new confirmation link. The answer never says whether the address has an account. */
	async requestNewLink(params: { email: string; captchaToken: string; site: ConfirmSite }) {
		return requestNewLink(this.ensureClient().auth, params);
	}

	/** Asks for a link to set a new password, with the same silence about the address. */
	async requestReset(params: { email: string; captchaToken: string; site: ConfirmSite }) {
		return requestReset(this.ensureClient().auth, params);
	}
}

// Singleton instance
export const authBridge = new AuthBridge();
