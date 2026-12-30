/**
 * Is there any sign that this visitor has a session, cheaply enough to ask
 * before loading the auth stack?
 *
 * The nav used to answer this by hydrating React and booting the Supabase
 * gateway on every page, 1.5MB of it, to render a "Sign In" link for the
 * visitors who have no session at all. The two places a session can actually
 * live are both readable without any of that: the gateway persists to
 * localStorage under `sb-auth-token`, and AuthBridge persists to the
 * `sb-auth-v2` IndexedDB database.
 *
 * A hint is not a session. It says only that the auth stack has something to
 * do; bootAuth still decides what is valid.
 */
const LS_KEY = 'sb-auth-token';
const IDB_NAME = 'sb-auth-v2';

export async function hasSessionHint(): Promise<boolean> {
	try {
		if (localStorage.getItem(LS_KEY)) return true;
	} catch {
		// Private mode, blocked storage: fall through to IDB.
	}

	try {
		// Firefox before 126 and Safari before 14 have no databases(). They get
		// the old behavior -- load the stack and let it decide -- rather than a
		// nav that silently never signs them in.
		if (typeof indexedDB?.databases !== 'function') return true;
		const dbs = await indexedDB.databases();
		return dbs.some((d) => d.name === IDB_NAME);
	} catch {
		return true;
	}
}
