// Decides whether a persisted session exists without loading supabase-js, the
// worker pool or the droid barrel, so an anonymous visitor never pays for them.
// 'unknown' must be treated as 'present': loading too much is the old
// behaviour, concluding "signed out" wrongly would hide a real session.
export type StoredSession = 'present' | 'absent' | 'unknown';

const AUTH_DB = 'sb-auth-v2';
const AUTH_STORE = 'kv';
const PEEK_TIMEOUT_MS = 2500;

// Supabase names its storage key sb-<ref>-auth-token and the PKCE verifier
// <key>-code-verifier; matching the substring errs toward "present" mid-OAuth.
const isAuthKey = (key: unknown): boolean =>
	typeof key === 'string' && key.includes('auth-token');

function inFlightAuthRedirect(): boolean {
	const { search, hash } = window.location;
	return (
		/[?&]code=/.test(search) ||
		/access_token=|refresh_token=|error_code=/.test(hash)
	);
}

function localStorageHasSession(): boolean | null {
	try {
		for (let i = 0; i < localStorage.length; i++) {
			if (isAuthKey(localStorage.key(i))) return true;
		}
		return false;
	} catch {
		return null;
	}
}

function idbHasSession(): Promise<StoredSession> {
	return new Promise((resolve) => {
		if (typeof indexedDB === 'undefined') return resolve('unknown');

		let created = false;
		let req: IDBOpenDBRequest;
		try {
			req = indexedDB.open(AUTH_DB);
		} catch {
			return resolve('unknown');
		}

		// No version means "open whatever exists"; an upgrade event therefore
		// means the database did not exist. Aborting keeps the peek from
		// creating it at version 1, which Dexie would later have to upgrade.
		req.onupgradeneeded = () => {
			created = true;
			req.transaction?.abort();
		};
		req.onerror = () => resolve(created ? 'absent' : 'unknown');
		req.onblocked = () => resolve('unknown');
		req.onsuccess = () => {
			const db = req.result;
			try {
				if (!db.objectStoreNames.contains(AUTH_STORE)) {
					db.close();
					return resolve('absent');
				}
				const keysReq = db
					.transaction(AUTH_STORE, 'readonly')
					.objectStore(AUTH_STORE)
					.getAllKeys();
				keysReq.onsuccess = () => {
					db.close();
					resolve(keysReq.result.some(isAuthKey) ? 'present' : 'absent');
				};
				keysReq.onerror = () => {
					db.close();
					resolve('unknown');
				};
			} catch {
				db.close();
				resolve('unknown');
			}
		};
	});
}

export async function peekStoredSession(): Promise<StoredSession> {
	if (typeof window === 'undefined') return 'unknown';
	if (inFlightAuthRedirect()) return 'unknown';

	const local = localStorageHasSession();
	if (local === null) return 'unknown';
	if (local) return 'present';

	return Promise.race([
		idbHasSession(),
		new Promise<StoredSession>((r) =>
			setTimeout(() => r('unknown'), PEEK_TIMEOUT_MS),
		),
	]);
}
