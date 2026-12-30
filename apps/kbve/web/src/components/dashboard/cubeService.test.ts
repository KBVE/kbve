import { describe, expect, it, vi } from 'vitest';
import { CubeHttpError, cubeLoad } from './cubeService';

const reply = (status: number, body: unknown) =>
	({ ok: status >= 200 && status < 300, status, json: async () => body }) as Response;

describe('cubeLoad', () => {
	it('posts the query to the proxy load route with the session', async () => {
		const go = vi.fn(async () => reply(200, { data: [{ 'pg_users.count': 3 }] }));
		const rows = await cubeLoad('tok', { measures: ['pg_users.count'] }, { fetch: go as typeof fetch });
		expect(rows).toEqual([{ 'pg_users.count': 3 }]);
		const [url, init] = go.mock.calls[0] as unknown as [string, RequestInit];
		expect(url).toMatch(/\/dashboard\/cube\/proxy\/load$/);
		expect(init.method).toBe('POST');
		expect((init.headers as Record<string, string>)['Authorization']).toBe('Bearer tok');
		expect(JSON.parse(String(init.body))).toEqual({ query: { measures: ['pg_users.count'] } });
	});

	it('asks again while Cube says to continue waiting', async () => {
		const go = vi
			.fn()
			.mockResolvedValueOnce(reply(200, { error: 'Continue wait' }))
			.mockResolvedValueOnce(reply(200, { data: [{ a: 1 }] }));
		expect(await cubeLoad('t', {}, { fetch: go as typeof fetch, waitMs: 0 })).toEqual([{ a: 1 }]);
		expect(go).toHaveBeenCalledTimes(2);
	});

	it('gives up on a query that never finishes rather than reporting no data', async () => {
		const go = vi.fn(async () => reply(200, { error: 'Continue wait' }));
		await expect(cubeLoad('t', {}, { fetch: go as typeof fetch, waitMs: 0 })).rejects.toThrow(/still working/);
	});

	it('carries the status for the gate and Cube’s own message otherwise', async () => {
		const forbidden = cubeLoad('t', {}, { fetch: (async () => reply(403, { error: 'Forbidden' })) as typeof fetch });
		await expect(forbidden).rejects.toBeInstanceOf(CubeHttpError);
		await expect(forbidden).rejects.toMatchObject({ status: 403 });
		await expect(
			cubeLoad('t', {}, { fetch: (async () => reply(503, { error: 'cube proxy not configured' })) as typeof fetch }),
		).rejects.toThrow('Cube proxy not configured');
		await expect(
			cubeLoad('t', {}, { fetch: (async () => reply(400, { error: "Cube 'ch_logs' not found" })) as typeof fetch }),
		).rejects.toThrow("Cube 'ch_logs' not found");
	});
});
