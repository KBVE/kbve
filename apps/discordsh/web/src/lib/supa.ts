import { SupabaseGateway, bootAuth } from '@kbve/astro';
import { authBridge, SUPABASE_URL, SUPABASE_ANON_KEY } from './authBridge';

export { authBridge, SUPABASE_URL, SUPABASE_ANON_KEY };

let _gateway: SupabaseGateway | null = null;
let _initPromise: Promise<void> | null = null;

export function initSupa(): Promise<void> {
	if (_initPromise) return _initPromise;

	_gateway = new SupabaseGateway();
	_initPromise = _gateway
		.init(SUPABASE_URL, SUPABASE_ANON_KEY)
		// The bridge is where the OAuth callback left the session, and reading it
		// paints the avatar before the shared worker has finished starting.
		.then(() => bootAuth(_gateway!, authBridge))
		.catch((e) => {
			_initPromise = null;
			throw e;
		});

	return _initPromise;
}

export function getSupa(): SupabaseGateway {
	if (!_gateway) throw new Error('Call initSupa() first');
	return _gateway;
}
