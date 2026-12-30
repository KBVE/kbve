/**
 * Loads the auth island, and only when it is worth loading.
 *
 * The navbar used to be one `client:only` React island, so every visitor on
 * every page downloaded React, @kbve/astro and @kbve/droid -- about 176KB
 * brotli -- to be shown a login glyph the server had already rendered. Nothing
 * in the header needs React except the avatar menu and the sign-in modal, and
 * those matter only to someone who clicks.
 *
 * So: a signed-out visitor pays nothing and the island arrives on the click
 * that needs it. A signed-in one is not made to click, because the session the
 * OAuth callback stores is a row in IndexedDB -- finding one is not proof of a
 * live session, but it is proof that an avatar is worth the bundle.
 */
let loading: Promise<void> | null = null;

/** Set by the island once it is mounted and able to open its own modal. */
let openSignIn: (() => void) | null = null;

/** A click that happened while the island was still downloading. */
let pending = false;

export function registerSignIn(open: () => void): void {
	openSignIn = open;
	if (pending) {
		pending = false;
		open();
	}
}

/**
 * The session lives where AuthBridge and the shared worker put it: the `kv`
 * store of the `sb-auth-v2` database. This used to look in localStorage, where
 * nothing on this site writes, so a visitor fresh from the OAuth callback was
 * shown "Sign in" until they clicked it.
 */
function hasStoredSession(): Promise<boolean> {
	return new Promise((resolve) => {
		let req: IDBOpenDBRequest;
		try {
			req = indexedDB.open('sb-auth-v2');
		} catch {
			resolve(false);
			return;
		}
		// No database yet means nobody has signed in on this origin. Aborting
		// the upgrade keeps this probe from creating an empty one that Dexie
		// would then have to migrate.
		req.onupgradeneeded = () => req.transaction?.abort();
		req.onerror = () => resolve(false);
		req.onblocked = () => resolve(false);
		req.onsuccess = () => {
			const db = req.result;
			const done = (found: boolean) => {
				db.close();
				resolve(found);
			};
			if (!db.objectStoreNames.contains('kv')) return done(false);
			const keys = db
				.transaction('kv', 'readonly')
				.objectStore('kv')
				.getAllKeys();
			keys.onsuccess = () =>
				done(keys.result.some((k) => String(k).endsWith('auth-token')));
			keys.onerror = () => done(false);
		};
	});
}

function load(): Promise<void> {
	loading ??= import('../components/navigation/mountNavAuth').then((m) =>
		m.mountNavAuth(),
	);
	return loading;
}

export function requestSignIn(): void {
	// Once mounted the island answers directly. Before that the intent is held
	// and replayed by registerSignIn -- not dispatched as an event, because
	// createRoot().render returns before the component has run its effects, so
	// an event sent on the next line arrives at nobody.
	if (openSignIn) {
		openSignIn();
		return;
	}
	pending = true;
	void load();
}

export function armNavAuth(): void {
	for (const el of document.querySelectorAll<HTMLElement>(
		'[data-nav-auth]',
	)) {
		el.addEventListener('click', requestSignIn);
	}

	void hasStoredSession().then((found) => {
		if (found) void load();
	});
}
