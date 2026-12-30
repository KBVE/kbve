import { createMailClient } from '@kbve/astro/mail/client';
import { authBridge } from './supa';

// meme.sh and herbmail.com read the same mailbox, because both sign in against
// the same Supabase and the address is derived from the username rather than
// from the site you happened to sign in on.
export const mail = createMailClient({
	getToken: async () => {
		try {
			return (await authBridge.getSession())?.access_token ?? null;
		} catch {
			return null;
		}
	},
});

export {
	MailError,
	describeMailError,
	cursorOf,
	threadCursorOf,
} from '@kbve/astro/mail/client';
export type {
	InboxRow,
	MessageDetail,
	MailboxStats,
	ThreadRow,
	ThreadDetail,
	Direction,
	Cursor,
} from '@kbve/astro/mail/client';
