import { test, expect } from '@playwright/test';
import { sampleRoutes } from './sampler';

const SITE = 'http://site.test';
const PAGES = Array.from({ length: 60 }, (_, i) => `/docs/page-${i}`);

const locs = (paths: string[]) =>
	paths.map((path) => `<loc>${SITE}${path}</loc>`).join('');

test.describe('Route sampler seed', () => {
	const realFetch = globalThis.fetch;
	const realLog = console.log;
	const realId = process.env['CI_PIPELINE_ID'];
	let printed: string[] = [];

	test.beforeEach(() => {
		printed = [];
		console.log = (line: string) => void printed.push(line);
		globalThis.fetch = async (url) =>
			new Response(
				String(url).endsWith('/sitemap-index.xml')
					? locs(['/sitemap-0.xml'])
					: locs(PAGES),
			);
	});

	test.afterEach(() => {
		console.log = realLog;
		globalThis.fetch = realFetch;
		setPipeline(realId);
	});

	function setPipeline(id: string | undefined) {
		if (id === undefined) delete process.env['CI_PIPELINE_ID'];
		else process.env['CI_PIPELINE_ID'] = id;
	}

	async function sampleFor(id: string | undefined) {
		setPipeline(id);
		return sampleRoutes(SITE);
	}

	test('each pipeline samples its own routes, and a retry the same ones', async () => {
		const first = await sampleFor('2000000001');
		const retry = await sampleFor('2000000001');
		const next = await sampleFor('2000000002');

		expect(first.sampled).toHaveLength(10);
		expect(retry.sampled).toEqual(first.sampled);
		expect(next.sampled).not.toEqual(first.sampled);
	});

	test('outside CI the seed is fixed', async () => {
		const local = await sampleFor(undefined);

		expect(local.seed).toBe(42);
		expect((await sampleFor('42')).sampled).toEqual(local.sampled);
	});

	test('the seed is printed in the form that repeats the run', async () => {
		await sampleFor('2000000001');

		expect(printed).toEqual([
			'route sample seed: CI_PIPELINE_ID=2000000001',
		]);
	});
});
