import InboxIsland from '@kbve/astro/mail/ui/InboxIsland';
import { authBridge, initSupa } from '../../lib/supa';
import { useLeaveOnSignOut } from '../../lib/signedOut';

const getToken = async () => {
	try {
		return (await authBridge.getSession())?.access_token ?? null;
	} catch {
		return null;
	}
};

/// herbmail's sign-in, handed to the inbox every KBVE site shares.
export default function ReactInbox() {
	return useLeaveOnSignOut() ? null : <InboxIsland initAuth={initSupa} getToken={getToken} />;
}
