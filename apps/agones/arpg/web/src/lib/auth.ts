import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { getSupabaseUrl, SUPABASE_ANON_KEY } from './supa';

let client: SupabaseClient | null = null;

function ensureClient(): SupabaseClient {
	if (client) return client;
	client = createClient(getSupabaseUrl(), SUPABASE_ANON_KEY, {
		auth: {
			persistSession: true,
			autoRefreshToken: true,
			detectSessionInUrl: true,
		},
	});
	return client;
}

export const authBridge = {
	async getSession() {
		const { data, error } = await ensureClient().auth.getSession();
		if (error) throw error;
		return data.session;
	},
	async signInWithOAuth(provider: 'github' | 'twitch' | 'discord') {
		const { data, error } = await ensureClient().auth.signInWithOAuth({
			provider,
			options: {
				redirectTo: `${window.location.origin}/`,
				scopes: provider === 'discord' ? 'identify email' : undefined,
			},
		});
		if (error) throw error;
		return data;
	},
	/**
	 * Make sure this account has a canonical `profile.username`, and hand back a
	 * token that carries it as the `kbve_username` claim.
	 *
	 * A player who signs in with OAuth here and never visits kbve.com has no
	 * username row, so the access-token hook signs no claim and the game server
	 * has nobody to admit. `proxy_ensure_username` takes no arguments — it reads
	 * `auth.uid()` and derives a name from the provider handle, so nothing a
	 * client says can pick or squat one. It is idempotent: a player who already
	 * has a name gets that name back.
	 *
	 * The claim is signed, so the current token cannot gain it; refreshing is
	 * what mints the one the server will accept. Null means the server could not
	 * be given a name to admit, and the caller shows the gate rather than
	 * connecting as nobody.
	 */
	async ensureUsername(): Promise<string | null> {
		const client = ensureClient();

		const { error } = await client
			.schema('profile')
			.rpc('proxy_ensure_username');
		if (error) throw error;

		const { data, error: refreshError } =
			await client.auth.refreshSession();
		if (refreshError) throw refreshError;
		return data.session?.access_token ?? null;
	},

	async signOut() {
		const { error } = await ensureClient().auth.signOut();
		if (error) throw error;
	},
};
