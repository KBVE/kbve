import { AuthBridge, type OAuthProvider } from '@kbve/astro/auth/AuthBridge';
import { IDBStorage } from '@kbve/astro/auth/IDBStorage';
import { signOutSite } from '@kbve/astro/auth/signOutSite';
import { getSupabaseUrl, SUPABASE_ANON_KEY } from './supa';

let bridge: AuthBridge | null = null;
let carried: Promise<void> | null = null;

/** supabase-js's default key, the one both the old localStorage client and the bridge store under. */
function sessionKey(url: string): string {
	return `sb-${new URL(url).hostname.split('.')[0]}-auth-token`;
}

/** A session the localStorage client kept moves to the bridge's store, so nobody signs in again. */
async function carryOldSession(key: string): Promise<void> {
	let old: string | null;
	try {
		old = localStorage.getItem(key);
	} catch {
		return;
	}
	if (!old) return;
	const store = new IDBStorage();
	try {
		if (!(await store.getItem(key))) await store.setItem(key, old);
		localStorage.removeItem(key);
	} catch (error) {
		console.warn('arpg could not carry the old session over', error);
	} finally {
		store.close();
	}
}

// Built on first use: the Discord Activity sets its proxied URL before then.
function shared(): AuthBridge {
	if (!bridge) {
		const url = getSupabaseUrl();
		bridge = new AuthBridge(url, SUPABASE_ANON_KEY, '/');
		carried = carryOldSession(sessionKey(url));
	}
	return bridge;
}

async function ready(): Promise<AuthBridge> {
	const b = shared();
	await carried;
	return b;
}

export const authBridge = {
	getSession: async () => (await ready()).getSession(),
	signInWithOAuth: (provider: OAuthProvider) =>
		shared().signInWithOAuth(provider),
	/** Never rejects: the stored session is gone whether or not the server answers. */
	signOut: async () => signOutSite(await ready()),
};
