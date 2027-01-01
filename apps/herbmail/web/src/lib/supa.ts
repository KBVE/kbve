// Subpaths, not the barrel: the barrel drags every shared UI component into the islands.
import { AuthBridge } from '@kbve/astro/auth/AuthBridge';
import { bootAuth } from '@kbve/astro/auth/bootAuth';
import { $auth, SupabaseGateway } from '@kbve/droid';

export const SUPABASE_URL = 'https://supabase.kbve.com';
export const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';

export const authBridge = new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY);

let _gateway: SupabaseGateway | null = null;
let _initPromise: Promise<void> | null = null;

/** Whether the session this page shows is the one stored; rejects when that cannot be read. */
async function sameStored(): Promise<boolean> {
	const stored = await authBridge.storedUserId();
	return stored !== null && stored === $auth.get().id;
}

export function initSupa(): Promise<void> {
	if (_initPromise) return _initPromise;

	_gateway = new SupabaseGateway();
	_initPromise = _gateway
		.init(SUPABASE_URL, SUPABASE_ANON_KEY)
		.then(() => bootAuth(_gateway!, undefined, sameStored))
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
