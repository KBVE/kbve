import type { SupabaseGateway } from '@kbve/droid';
import type { AuthBridge } from './AuthBridge';
import { withDeadline } from './deadline';

const STORED_SESSION = /^sb-(.+-)?auth-token/;

export async function signOutSite(
	bridge: Pick<AuthBridge, 'signOut'>,
	gateway?: Pick<SupabaseGateway, 'signOut'> | null,
): Promise<void> {
	try {
		await bridge.signOut();
	} catch {
	}
	try {
		if (gateway) await withDeadline(gateway.signOut());
	} catch {
	}
	try {
		for (const key of Object.keys(localStorage)) {
			if (STORED_SESSION.test(key)) localStorage.removeItem(key);
		}
	} catch {
	}
}
