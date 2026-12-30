import { AuthBridge, SupabaseGateway, bootAuth } from '@kbve/astro';

import { SUPABASE_ANON_KEY, SUPABASE_URL } from './supabase-env';

export { SUPABASE_ANON_KEY, SUPABASE_URL };

export const authBridge = new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY);

let _gateway: SupabaseGateway | null = null;
let _initPromise: Promise<void> | null = null;

export function initSupa(): Promise<void> {
	if (_initPromise) return _initPromise;

	_gateway = new SupabaseGateway();
	_initPromise = _gateway
		.init(SUPABASE_URL, SUPABASE_ANON_KEY)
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
