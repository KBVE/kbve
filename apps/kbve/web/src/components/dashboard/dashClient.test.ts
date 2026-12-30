import { afterEach, describe, expect, it, vi } from 'vitest';

const session = vi.hoisted(() => ({ token: 't' as string | null }));
vi.mock('./sessionFetch', () => ({ sessionToken: async () => session.token }));
vi.mock('@/lib/dashProxyBase', () => ({ DASH_PROXY_BASE: '/dash' }));

import { dashGetAs, metricsGetAs, sessionDashGet } from './dashClient';

const stub = () => {
	const f = vi.fn(async (_url: string, _init: RequestInit) => new Response('{}'));
	vi.stubGlobal('fetch', f);
	return f;
};
afterEach(() => vi.unstubAllGlobals());

describe('the dashboard client', () => {
	it('adds the token beside the caller’s headers', async () => {
		const f = stub();
		await dashGetAs('abc')('/dashboard/x', { method: 'POST', headers: { 'Content-Type': 'a/b' } });
		expect(f.mock.calls[0]).toMatchObject([
			'/dash/dashboard/x',
			{ method: 'POST', headers: { 'Content-Type': 'a/b', Authorization: 'Bearer abc' } },
		]);
	});

	it('asks the metrics service itself for its own paths', async () => {
		const f = stub();
		await metricsGetAs('abc')('/api/v1/perf?limit=1');
		expect(f.mock.calls[0]).toMatchObject([
			'https://metrics.kbve.com/api/v1/perf?limit=1',
			{ headers: { Authorization: 'Bearer abc' } },
		]);
	});

	it('stops when the caller does', async () => {
		const f = stub();
		const ctl = new AbortController();
		await dashGetAs('abc')('/dashboard/x', { signal: ctl.signal });
		ctl.abort();
		expect(f.mock.calls[0][1].signal!.aborted).toBe(true);
	});

	it('asks nothing of the proxy without a session', async () => {
		const f = stub();
		session.token = null;
		expect((await sessionDashGet('/dashboard/x')).status).toBe(401);
		expect(f).not.toHaveBeenCalled();
	});
});
