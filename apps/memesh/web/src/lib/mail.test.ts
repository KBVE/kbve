import { describe, expect, it } from 'vitest';
import {
	createMailClient,
	describeMailError,
	MailError,
	cursorOf,
	threadCursorOf,
	type InboxRow,
	type ThreadRow,
} from '@kbve/astro/mail/client';

interface Call {
	url: string;
	init: RequestInit;
}

function harness(
	respond: (call: Call) => Response,
	token: string | null = 'tok',
) {
	const calls: Call[] = [];
	const client = createMailClient({
		getToken: async () => token,
		fetch: (async (url: string, init: RequestInit = {}) => {
			const call = { url: String(url), init };
			calls.push(call);
			return respond(call);
		}) as unknown as typeof fetch,
	});
	return { client, calls };
}

const ok = (body: unknown) =>
	new Response(JSON.stringify(body), {
		status: 200,
		headers: { 'content-type': 'application/json' },
	});

describe('the mail client', () => {
	it('asks the gateway for a relative path, so the bearer stays same-origin', async () => {
		const { client, calls } = harness(() => ok({ messages: [] }));
		await client.inbox();
		expect(calls[0].url).toBe('/mail/inbox');
		expect(new Headers(calls[0].init.headers).get('authorization')).toBe(
			'Bearer tok',
		);
	});

	it('names every endpoint the service actually serves', async () => {
		const { client, calls } = harness(() => ok({}));
		await client.mailbox();
		await client.threads();
		await client.thread('t1');
		await client.message('m1');
		await client.send({ to: 'a@b.co', subject: 'hi', body: 'yo' });
		expect(calls.map((c) => c.url)).toEqual([
			'/mail/me',
			'/mail/threads',
			'/mail/threads/t1',
			'/mail/messages/m1',
			'/mail/send',
		]);
	});

	it('escapes an id rather than pasting it into the path', async () => {
		const { client, calls } = harness(() => ok({}));
		await client.thread('a/b?c');
		expect(calls[0].url).toBe('/mail/threads/a%2Fb%3Fc');
	});

	it('pages with the cursor the previous page ended on', async () => {
		const { client, calls } = harness(() => ok({ threads: [] }));
		await client.threads({
			limit: 20,
			cursor: { before: '2026-09-25T00:00:00Z', before_id: 'x1' },
			direction: 'in',
		});
		const url = new URL(calls[0].url, 'https://meme.sh');
		expect(url.searchParams.get('limit')).toBe('20');
		expect(url.searchParams.get('before')).toBe('2026-09-25T00:00:00Z');
		expect(url.searchParams.get('before_id')).toBe('x1');
		expect(url.searchParams.get('direction')).toBe('in');
	});

	it('sends no query string when there is nothing to page by', async () => {
		const { client, calls } = harness(() => ok({ threads: [] }));
		await client.threads({ cursor: null, direction: null });
		expect(calls[0].url).toBe('/mail/threads');
	});

	it('refuses before the request when there is no session', async () => {
		const { client, calls } = harness(() => ok({}), null);
		await expect(client.inbox()).rejects.toMatchObject({
			status: 401,
			reason: 'signed_out',
		});
		// Nothing was sent: an unauthenticated call is not the server's to
		// answer, and sending it would log a 401 per page load.
		expect(calls).toHaveLength(0);
	});

	it("carries the service's own reason out of the error body", async () => {
		const { client } = harness(
			() =>
				new Response(JSON.stringify({ error: 'not_a_reply' }), {
					status: 403,
					headers: { 'content-type': 'application/json' },
				}),
		);
		await expect(
			client.send({ to: 'a@b.co', subject: 's', body: 'b' }),
		).rejects.toMatchObject({ status: 403, reason: 'not_a_reply' });
	});

	it('survives an error body that is not json, which is what a gateway returns', async () => {
		const { client } = harness(
			() => new Response('<html>502</html>', { status: 502 }),
		);
		await expect(client.inbox()).rejects.toBeInstanceOf(MailError);
	});

	it('sets a json content type only when there is a body', async () => {
		const { client, calls } = harness(() => ok({}));
		await client.inbox();
		expect(new Headers(calls[0].init.headers).get('content-type')).toBeNull();
		await client.send({ to: 'a@b.co', subject: 's', body: 'b' });
		expect(new Headers(calls[1].init.headers).get('content-type')).toBe(
			'application/json',
		);
	});
});

describe('cursors', () => {
	it('are taken from the row the page ended on', () => {
		const row = {
			id: 'm9',
			received_at: '2026-09-25T10:00:00Z',
		} as InboxRow;
		expect(cursorOf(row)).toEqual({
			before: '2026-09-25T10:00:00Z',
			before_id: 'm9',
		});

		const thread = {
			thread_id: 't9',
			last_activity: '2026-09-24T10:00:00Z',
		} as ThreadRow;
		expect(threadCursorOf(thread)).toEqual({
			before: '2026-09-24T10:00:00Z',
			before_id: 't9',
		});
	});
});

describe('error wording', () => {
	it('explains the reply-only rule rather than reporting a code', () => {
		expect(describeMailError(new MailError(403, 'not_a_reply'))).toMatch(
			/written to you first/,
		);
		expect(describeMailError(new MailError(403, 'no_username'))).toMatch(
			/username/,
		);
	});

	it('still says something for a reason it has never seen', () => {
		expect(describeMailError(new MailError(500, 'kaboom'))).toContain('kaboom');
		expect(describeMailError(new Error('nope'))).toMatch(/Try again/);
	});
});
