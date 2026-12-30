import { describe, expect, it } from 'vitest';
import { AppHealthCodes, DeploymentsSchema } from '@kbve/proto/platform-schema';
import {
	degradedNames,
	deploymentsStatus,
	failureStatus,
	fetchDeployments,
	healthName,
	statusName,
	summarizeArgo,
	type DashGet,
} from './index';

const json = (body: unknown, status = 200) =>
	new Response(JSON.stringify(body), { status });

const app = (name: string, health: string, sync: string) => ({
	metadata: { name },
	spec: { destination: { namespace: name } },
	status: { health: { status: health }, sync: { status: sync } },
});

// The same fixture as dashboard-proxy's deployments::tests, so the fallback
// and the server cannot drift apart unnoticed.
const ARGO = {
	items: [
		app('ok', 'Healthy', 'Synced'),
		app('drift', 'Healthy', 'OutOfSync'),
		app('rolling', 'Progressing', 'Synced'),
		app('broken', 'Degraded', 'Synced'),
		app('gone', 'Missing', 'OutOfSync'),
	],
};

describe('summarizeArgo', () => {
	it('matches the server: counts, worst first, degraded status', () => {
		const d = summarizeArgo(ARGO, 7);
		expect([
			d.total,
			d.healthy,
			d.synced,
			d.out_of_sync,
			d.degraded,
			d.progressing,
		]).toEqual([5, 2, 3, 2, 2, 1]);
		expect(d.attention?.map((a) => a.name)).toEqual([
			'gone',
			'broken',
			'rolling',
			'drift',
		]);
		expect(deploymentsStatus(d)).toBe('degraded');
		expect(d.attention?.[0].health).toBe(AppHealthCodes.APP_HEALTH_MISSING);
		expect(DeploymentsSchema.safeParse(d).success).toBe(true);
	});

	it('matches the server on apps nobody could judge', () => {
		const status = (...items: object[]) =>
			statusName(summarizeArgo({ items }, 0).status);
		expect(status()).toBe('unavailable');
		expect(status(app('a', 'Unknown', 'Synced'))).toBe('unavailable');
		expect(
			status(app('a', 'Healthy', 'Synced'), app('b', 'Unknown', 'Synced')),
		).toBe('degraded');
		expect(status(app('a', 'Progressing', 'OutOfSync'))).toBe('ok');
	});

	it('names only the degraded and missing apps', () => {
		expect(degradedNames(summarizeArgo(ARGO, 0))).toEqual(['gone', 'broken']);
	});
});

describe('fetchDeployments', () => {
	it('parses the server summary with the generated schema', async () => {
		const server = summarizeArgo(ARGO, 9);
		const get: DashGet = async (path, init) => {
			expect(path).toBe('/dashboard/cluster/v1/deployments');
			expect(init?.method).toBe('POST');
			return json(server);
		};
		expect(await fetchDeployments(get)).toEqual(server);
	});

	it('falls back to the raw Argo list on a proxy without the route', async () => {
		const get: DashGet = async (path) =>
			path.endsWith('/deployments') ? json({}, 404) : json(ARGO);
		expect((await fetchDeployments(get))?.total).toBe(5);
	});

	it('refuses an answer the proto does not allow', async () => {
		const get: DashGet = async () => json({ total: 'five' });
		expect(await fetchDeployments(get)).toBeNull();
	});
});

describe('names', () => {
	it('reads enum codes by their proto names', () => {
		expect(statusName(1)).toBe('ok');
		expect(statusName(0)).toBe('unavailable');
		expect(healthName(4)).toBe('missing');
	});

	it('calls only a failing server an outage', () => {
		expect(failureStatus(500, true)).toBe('error');
		expect(failureStatus(503, true)).toBe('unavailable');
		expect(failureStatus(401, true)).toBe('unavailable');
		expect(failureStatus(null, true)).toBe('unavailable');
	});
});
