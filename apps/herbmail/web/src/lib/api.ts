import {
	createMailClient,
	describeMailError,
	MailError,
	type Cursor,
	type Direction,
	type MessageDetail,
	type SendRequest,
} from '@kbve/astro/mail/client';
import { authBridge } from './supa';

// The same client meme.sh and kbve.com use: every site routes /mail to the one
// mail-service on its own origin, so only the token getter is ours.
const mail = createMailClient({
	getToken: async () => {
		try {
			return (await authBridge.getSession())?.access_token ?? null;
		} catch {
			return null;
		}
	},
});

export { MailError as ApiError, cursorOf, threadCursorOf } from '@kbve/astro/mail/client';
export type {
	InboxRow,
	Attachment,
	MessageDetail,
	MailboxStats,
	ThreadRow,
	ThreadDetail,
	Direction,
	Cursor,
} from '@kbve/astro/mail/client';
export type ThreadMessage = MessageDetail;

interface PageOptions {
	limit?: number;
	cursor?: Cursor | null;
	direction?: Direction | null;
}

export const listInbox = (opts: PageOptions = {}) => mail.inbox(opts);
export const listThreads = (opts: PageOptions = {}) => mail.threads(opts);
export const getThread = (id: string) => mail.thread(id);
export const getMessage = (id: string) => mail.message(id);
export const getMailbox = () => mail.mailbox();
export const sendMail = (body: SendRequest) => mail.send(body);
export const describeSendError = describeMailError;

/// The username lives on the KBVE profile, not in the mail service, so the
/// claim goes to kbve.com; it answers a 400 with `message`, a 409 with `error`.
export async function claimUsername(username: string): Promise<string> {
	const session = await authBridge.getSession().catch(() => null);
	if (!session?.access_token) throw new MailError(401, 'Your session ended. Sign in again.');
	const res = await fetch('https://kbve.com/api/v1/profile/username', {
		method: 'POST',
		headers: { authorization: `Bearer ${session.access_token}`, 'content-type': 'application/json' },
		body: JSON.stringify({ username }),
	});
	const body = (await res.json().catch(() => ({}))) as { username?: string; error?: string; message?: string };
	if (res.ok) return body.username ?? username.toLowerCase();
	if (res.status === 409) throw new MailError(409, 'That name is taken, or this account already has one.');
	if (res.status === 401) throw new MailError(401, 'Your session ended. Sign in again.');
	throw new MailError(res.status, body.message ?? body.error ?? 'Could not save that name. Try again.');
}
