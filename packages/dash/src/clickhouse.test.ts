import { describe, expect, it, vi } from 'vitest';
import {
	ForbiddenError,
	fetchIndexedLogs,
	fetchLogSummary,
	fetchStats,
	fetchVolume,
	readErrorGroups,
} from './clickhouse';
import type { DashGet } from './client';

const answers = (rows: object[]) =>
	vi.fn<DashGet>(async () => Response.json({ rows, count: rows.length }));
const sent = (get: ReturnType<typeof answers>) => {
	const [path, init] = get.mock.calls[0];
	return [path, JSON.parse(init!.body as string)];
};

describe('ClickHouse reads', () => {
	it('sends only the filters that are set', async () => {
		const get = answers([]);
		await fetchIndexedLogs(get, { namespace: 'kbve', fromTs: 1, toTs: 2, search: '' });
		expect(sent(get)).toEqual([
			'/dashboard/clickhouse/v1/logs',
			{ minutes: 60, limit: 200, pod_namespace: 'kbve', from_ts: 1, to_ts: 2 },
		]);
	});

	it('asks each route for its window', async () => {
		const stats = answers([]);
		await fetchStats(stats, 60, { offset: 60, hideHeartbeat: true });
		expect(sent(stats)).toEqual([
			'/dashboard/clickhouse/v1/stats',
			{ minutes: 60, offset_minutes: 60, hide_heartbeat: true },
		]);
		const volume = answers([]);
		await fetchVolume(volume, 60, 30, 'kbve', false);
		expect(sent(volume)).toEqual([
			'/dashboard/clickhouse/v1/volume',
			{ minutes: 60, bucket_seconds: 30, pod_namespace: 'kbve' },
		]);
		const errors = answers([]);
		await readErrorGroups(errors, 60, '');
		expect(sent(errors)).toEqual(['/dashboard/clickhouse/v1/errors', { minutes: 60, limit: 100 }]);
	});

	it('tells a refusal from a failure', async () => {
		const status = (n: number): DashGet => async () => new Response('', { status: n });
		await expect(fetchStats(status(403), 60)).rejects.toBeInstanceOf(ForbiddenError);
		await expect(fetchStats(status(502), 60)).rejects.toMatchObject({
			status: 502,
			message: 'ClickHouse stats: HTTP 502',
		});
	});
});

describe('the log summary', () => {
	const stat = (pod_namespace: string, level: string, cnt: number) => ({
		pod_namespace,
		service: 's',
		level,
		cnt,
	});

	it('adds up the hour by level', async () => {
		const get = answers([stat('a', 'error', 2), stat('a', 'info', 5), stat('b', 'warn', 3)]);
		expect(await fetchLogSummary(get)).toEqual({ totalLogs: 10, errors: 2, warns: 3, namespaces: 2 });
	});

	it('has no figures for an hour without a line, or without an answer', async () => {
		expect(await fetchLogSummary(answers([]))).toBeNull();
		expect(await fetchLogSummary(answers([stat('a', 'error', 0)]))).toBeNull();
		expect(await fetchLogSummary(async () => new Response('', { status: 502 }))).toBeNull();
	});
});
