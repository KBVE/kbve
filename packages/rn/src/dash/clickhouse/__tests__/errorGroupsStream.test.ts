import { describe, it, expect, vi } from 'vitest';
import { createErrorGroupsStream } from '../errorGroupsStream';

describe('errorGroupsStream', () => {
	it('posts its params to the errors read', async () => {
		const getToken = vi.fn(async () => 'tok');
		const fetchSpy = vi.fn().mockResolvedValue({ ok: true, status: 200, json: async () => ({ rows: [], count: 0 }) });
		global.fetch = fetchSpy;
		const store = createErrorGroupsStream({ getToken });
		store.setParams({ minutes: 1440, pod_namespace: 'kbve' });
		await Promise.resolve(); await Promise.resolve();
		const [url, init] = fetchSpy.mock.calls.at(-1)!;
		expect(url).toBe('/dashboard/clickhouse/v1/errors');
		expect(JSON.parse(init.body)).toMatchObject({ minutes: 1440, pod_namespace: 'kbve' });
	});
});
