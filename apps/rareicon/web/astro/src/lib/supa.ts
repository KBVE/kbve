// Imported by their own module paths, not the `@kbve/astro` barrel. The
// barrel re-exports the React component library, and /play is an Astro page
// with no framework island on it -- so vite-plugin-react transforms those
// .tsx modules, their refresh prelude finds no preamble, and the whole graph
// throws before the auth bridge exists. None of these three is React.
import { AuthBridge } from '@kbve/astro/auth/AuthBridge';
import { bootAuth } from '@kbve/astro/auth/bootAuth';
import { SupabaseGateway } from '@kbve/droid';

export const SUPABASE_URL = 'https://supabase.kbve.com';
export const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';

// The trailing slash is the whole point: this site is `trailingSlash:
// 'always'`, so `/auth/callback` is a 404 on the dev server and a 301 on the
// deployed one, and the URL a provider sends a player back to is the one URL
// that cannot afford either -- the fragment on it is the session.
export const authBridge = new AuthBridge(
	SUPABASE_URL,
	SUPABASE_ANON_KEY,
	'/auth/callback/',
);

let _gateway: SupabaseGateway | null = null;
let _initPromise: Promise<void> | null = null;

export function initSupa(): Promise<void> {
	if (_initPromise) return _initPromise;

	// Held in a local as well as the module slot: the slot is nullable for
	// `getSupa`'s sake, and reading it back inside the callback needed an
	// assertion to say what this scope already knows.
	const gateway = new SupabaseGateway();
	_gateway = gateway;
	_initPromise = gateway
		.init(SUPABASE_URL, SUPABASE_ANON_KEY)
		.then(() => bootAuth(gateway, authBridge))
		.catch((error: unknown) => {
			_initPromise = null;
			throw error;
		});

	return _initPromise;
}

export function getSupa(): SupabaseGateway {
	if (!_gateway) throw new Error('Call initSupa() first');
	return _gateway;
}
