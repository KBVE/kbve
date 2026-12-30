import type { SupabaseGateway } from '@kbve/droid';
import type { AuthBridge } from './AuthBridge';
import { withDeadline } from './deadline';

const STORED_SESSION = /^sb-(.+-)?auth-token/;

/** Ends this site's session wherever it is kept, whether or not anything answers. */
export async function signOutSite(
	bridge: Pick<AuthBridge, 'signOut'>,
	gateway?: Pick<SupabaseGateway, 'signOut'> | null,
): Promise<void> {
	try {
		await bridge.signOut();
	} catch {
		// The bridge has dropped its own copy.
	}
	try {
		if (gateway) await withDeadline(gateway.signOut());
	} catch {
		// The worker reads the store the bridge has emptied.
	}
	try {
		for (const key of Object.keys(localStorage)) {
			if (STORED_SESSION.test(key)) localStorage.removeItem(key);
		}
	} catch {
		// Blocked storage holds no session.
	}
}
