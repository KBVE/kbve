import InboxIsland from '@kbve/astro/mail/ui/InboxIsland';
import { initSupa } from '@/lib/supa';
import { forumSession } from '@/lib/forum-auth';

// forumSession waits out the worker gateway's hydration, which a bare
// getSession() would read as signed out.
const getToken = async () => (await forumSession())?.access_token ?? null;
const initAuth = () => initSupa();

/// kbve.com's sign-in, handed to the inbox every KBVE site shares.
export default function ReactKbveInbox() {
	return <InboxIsland initAuth={initAuth} getToken={getToken} />;
}
