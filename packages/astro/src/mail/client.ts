/**
 * Typed client for services/mail, the one mail API every surface shares.
 *
 * It takes a token getter rather than a session: each site builds its own
 * AuthBridge in its own lib/supa.ts, so there is no singleton here to import.
 *
 * Paths are relative on purpose. The gateway sends /mail to mail-service from
 * each site's own HTTPRoute, which keeps the browser same-origin -- the bearer
 * never crosses an origin and no CORS allowlist has to learn about a new site
 * before that site can read a mailbox.
 */

import type {
	Attachment,
	InboxRow,
	Mailbox,
	Message,
	SendRequest,
	SendResult,
	Thread,
	ThreadRow,
} from '@kbve/proto/mail-schema';

export type {
	Attachment,
	InboxRow,
	Mailbox,
	Message,
	SendRequest,
	SendResult,
	Thread,
	ThreadRow,
};
/** @deprecated kbve.mail.v1 names: Mailbox, Message, Thread. */
export type MailboxStats = Mailbox;
export type MessageDetail = Message;
export type ThreadDetail = Thread;

export type Direction = 'in' | 'out';

export interface Cursor {
	before: string;
	before_id: string;
}

export class MailError extends Error {
	status: number;
	reason: string;
	constructor(status: number, reason: string) {
		super(reason);
		this.name = 'MailError';
		this.status = status;
		this.reason = reason;
	}
}

export interface MailClientOptions {
	/** Resolves the current access token, or null when signed out. */
	getToken: () => Promise<string | null>;
	/** Overridable for tests; the default is the same-origin gateway path. */
	base?: string;
	fetch?: typeof fetch;
}

/**
 * The public mail routes, in one list that every site's docs, llms.txt and
 * landing pages read, so a route described anywhere is described the same.
 */
export const MAIL_ENDPOINTS = [
	{ method: 'GET', path: '/mail/me', summary: 'Your address and message counts' },
	{
		method: 'GET',
		path: '/mail/threads',
		summary:
			'Conversations, newest activity first. ?direction=in|out, ?limit=1..200 (default 50), page with before=<last_activity>&before_id=<thread_id>',
	},
	{ method: 'GET', path: '/mail/threads/:id', summary: 'Every message in one conversation, oldest first; body.reply_text is each turn without its quoted history' },
	{
		method: 'GET',
		path: '/mail/inbox',
		summary: 'Single messages, newest first. Same filters; page with before=<received_at>&before_id=<id>',
	},
	{
		method: 'GET',
		path: '/mail/blocked',
		summary: 'Mail a receive rule held back, newest first. Never pushed to webhooks; page as /mail/inbox',
	},
	{ method: 'GET', path: '/mail/messages/:id', summary: 'One message with its decoded body: text, reply_text (without the quoted history), html, attachments' },
	{
		method: 'POST',
		path: '/mail/send',
		summary: 'A reply: { to, subject, body, in_reply_to }. Plain text, up to 64 KiB',
	},
	{
		method: 'POST',
		path: '/mail/reply',
		summary:
			"Answer a conversation: { thread_id, body }. Goes to its last inbound message's sender",
	},
] as const;

export function cursorOf(row: InboxRow): Cursor {
	return { before: row.received_at, before_id: row.id };
}

export function threadCursorOf(row: ThreadRow): Cursor {
	return { before: row.last_activity, before_id: row.thread_id };
}

interface PageOptions {
	limit?: number;
	cursor?: Cursor | null;
	direction?: Direction | null;
}

function pageQuery(opts: PageOptions): string {
	const q = new URLSearchParams();
	if (opts.limit) q.set('limit', String(opts.limit));
	if (opts.cursor) {
		q.set('before', opts.cursor.before);
		q.set('before_id', opts.cursor.before_id);
	}
	if (opts.direction) q.set('direction', opts.direction);
	const qs = q.toString();
	return qs ? `?${qs}` : '';
}

export function createMailClient(options: MailClientOptions) {
	const base = options.base ?? '/mail';
	const doFetch = options.fetch ?? globalThis.fetch;

	async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
		const token = await options.getToken();
		// Distinguished from the API's own 401 so a caller can tell "sign in"
		// from "your session expired mid-request".
		if (!token) throw new MailError(401, 'signed_out');

		const headers = new Headers(init.headers);
		headers.set('authorization', `Bearer ${token}`);
		if (init.body) headers.set('content-type', 'application/json');

		const res = await doFetch(`${base}${path}`, {
			...init,
			headers,
			cache: 'no-store',
		});

		if (!res.ok) {
			let reason = res.statusText || `http_${res.status}`;
			try {
				const body = (await res.json()) as { error?: string };
				if (body?.error) reason = body.error;
			} catch {
				// A non-JSON body is what a gateway error looks like; the
				// status is the only thing worth reporting then.
			}
			throw new MailError(res.status, reason);
		}

		return (await res.json()) as T;
	}

	return {
		mailbox: () => request<Mailbox>('/me'),
		inbox: (opts: PageOptions = {}) =>
			request<{ messages: InboxRow[] }>(`/inbox${pageQuery(opts)}`),
		threads: (opts: PageOptions = {}) =>
			request<{ threads: ThreadRow[] }>(`/threads${pageQuery(opts)}`),
		thread: (id: string) =>
			request<Thread>(`/threads/${encodeURIComponent(id)}`),
		message: (id: string) =>
			request<Message>(`/messages/${encodeURIComponent(id)}`),
		send: (body: SendRequest) =>
			request<SendResult>('/send', {
				method: 'POST',
				body: JSON.stringify(body),
			}),
		reply: (thread_id: string, body: string) =>
			request<SendResult>('/reply', {
				method: 'POST',
				body: JSON.stringify({ thread_id, body }),
			}),
	};
}

export type MailClient = ReturnType<typeof createMailClient>;

/**
 * The API's `error` strings, in words a reader can act on.
 *
 * `not_a_reply` is the one worth knowing: the mailbox only lets you write to
 * someone who has written to you first, so it is a rule rather than a fault.
 */
export function describeMailError(err: unknown): string {
	if (!(err instanceof MailError)) return 'Could not send. Try again.';
	switch (err.reason) {
		case 'not_a_reply':
			return 'You can only reply to people who have written to you first.';
		case 'daily_cap':
			return 'Sending is paused on this account for now. Try again later.';
		case 'no_username':
			return 'Pick a username on kbve.com first; it becomes your address.';
		case 'self':
			return 'That is your own address.';
		case 'bad_recipient':
			return 'That address does not look valid.';
		case 'empty_body':
			return 'Write something first.';
		case 'too_large':
		case 'message too large':
			return 'Message is too long (64 KiB max).';
		case 'signed_out':
		case 'token expired':
		case 'invalid token':
			return 'Your session ended. Sign in again.';
		case 'relay failed':
			return 'Mail server refused the message. Try again in a minute.';
		default:
			return `Could not send (${err.reason}).`;
	}
}
