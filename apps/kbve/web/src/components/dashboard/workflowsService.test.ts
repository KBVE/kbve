import { describe, it, expect, vi } from 'vitest';
import { HttpError, POLL_TRIES, WINDMILL, client } from './workflowsService';

const json = (body: unknown, status = 200) =>
	new Response(JSON.stringify(body), {
		status,
		headers: { 'content-type': 'application/json' },
	});

const deps = (routes: (url: string, init?: RequestInit) => Response) => ({
	token: async () => 'tok',
	fetch: vi.fn(async (u: RequestInfo | URL, init?: RequestInit) =>
		routes(String(u), init),
	) as unknown as typeof fetch,
	sleep: async () => {},
});

describe('workflowsService', () => {
	it('sends the session as a bearer token', async () => {
		const d = deps(() => json([]));
		await client(d).scripts();
		const init = (d.fetch as unknown as ReturnType<typeof vi.fn>).mock
			.calls[0][1] as RequestInit;
		expect((init.headers as Record<string, string>).Authorization).toBe(
			'Bearer tok',
		);
	});

	it('refuses to call without a session', async () => {
		const d = { ...deps(() => json([])), token: async () => null };
		await expect(client(d).scripts()).rejects.toMatchObject({ status: 401 });
	});

	it('carries a 403 as an HttpError the page can gate on', async () => {
		const err = await client(deps(() => json({}, 403)))
			.scripts()
			.catch((e) => e);
		expect(err).toBeInstanceOf(HttpError);
		expect(err.status).toBe(403);
	});

	it('runs with the argument under the script’s first parameter, then polls', async () => {
		let polls = 0;
		const bodies: string[] = [];
		const d = deps((url, init) => {
			if (url.endsWith('/scripts/get/p/f/web/poem'))
				return json({ schema: { order: ['author'], properties: { author: {} } } });
			if (url.endsWith('/jobs/run/p/f/web/poem')) {
				bodies.push(String(init?.body));
				return new Response('"job-1"');
			}
			if (url.endsWith('/get_result_maybe/job-1'))
				return ++polls < 3
					? json({ completed: false })
					: json({ completed: true, success: true, result: { lines: ['x'] } });
			return json({}, 404);
		});
		expect(await client(d).run('f/web/poem', 'Keats')).toEqual({ lines: ['x'] });
		expect(bodies).toEqual(['{"author":"Keats"}']);
		expect(polls).toBe(3);
	});

	it('runs with no body and no schema lookup when the argument is blank', async () => {
		const seen: string[] = [];
		const d = deps((url) => {
			seen.push(url);
			if (url.includes('/jobs/run/')) return new Response('job-2');
			return json({ completed: true, success: true, result: 'ok' });
		});
		expect(await client(d).run('f/web/joke', '')).toBe('ok');
		expect(seen.some((u) => u.includes('/scripts/get/'))).toBe(false);
		expect(seen[0]).toBe(`${WINDMILL}/jobs/run/p/f/web/joke`);
	});

	it('surfaces a failed job’s error and gives up after the poll budget', async () => {
		const failed = deps((url) =>
			url.includes('/jobs/run/')
				? new Response('j')
				: json({ completed: true, success: false, result: { error: { message: 'boom' } } }),
		);
		await expect(client(failed).run('f/web/joke', '')).rejects.toThrow('boom');

		let polls = 0;
		const stuck = deps((url) => {
			if (url.includes('/jobs/run/')) return new Response('j');
			polls++;
			return json({ completed: false });
		});
		await expect(client(stuck).run('f/web/joke', '')).rejects.toThrow(
			'Still running',
		);
		expect(polls).toBe(POLL_TRIES);
	});

	it('reads firecracker lists out of their envelopes', async () => {
		const d = deps((url) =>
			url.endsWith('/vm')
				? json({ vms: [{ vm_id: 'a' }], count: 1 })
				: json({ endpoints: [], count: 0 }),
		);
		expect(await client(d).vms()).toEqual([{ vm_id: 'a' }]);
		expect(await client(d).endpoints()).toEqual([]);
	});
});
