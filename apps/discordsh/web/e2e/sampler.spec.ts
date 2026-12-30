import { test, expect } from '@playwright/test';
import { sampleRoutes } from './sampler';

const SITE = 'http://site.test';
const PAGES = Array.from({ length: 60 }, (_, i) => `/docs/page-${i}`);

const locs = (paths: string[]) =>
	paths.map((path) => `<loc>${SITE}${path}</loc>`).join('');

test.describe('Route sampler', () => {
	const realFetch = globalThis.fetch;
	const realLog = console.log;
	const realId = process.env['CI_PIPELINE_ID'];
	let printed: string[] = [];
	// A body, an error status, or a network failure.
	let served: Record<string, string | number | Error>;

	test.beforeEach(() => {
		printed = [];
		console.log = (line: string) => void printed.push(line);
		served = {
			'/sitemap-index.xml': locs(['/sitemap-0.xml']),
			'/sitemap-0.xml': locs(PAGES),
		};
		globalThis.fetch = async (url) => {
			const answer = served[new URL(String(url)).pathname] ?? 404;
			if (answer instanceof Error) throw answer;
			return typeof answer === 'number'
				? new Response('', { status: answer })
				: new Response(answer);
		};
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

	test('server pages are core and sampled like any other page', async () => {
		served['/sitemap-0.xml'] = locs([
			'/',
			'/servers/',
			'/servers/webhooks/',
			'/servers/submit/',
		]);

		const { core, sampled } = await sampleFor('2000000001');

		expect(core).toContain('/servers/');
		expect(sampled.sort()).toEqual([
			'/servers/submit',
			'/servers/webhooks',
		]);
	});

	test('a sitemap that answers an error fails the run, naming it', async () => {
		served['/sitemap-0.xml'] = 500;

		await expect(sampleFor('2000000001')).rejects.toThrow(
			`${SITE}/sitemap-0.xml → 500`,
		);
	});

	test('a sitemap that cannot be reached fails the run, naming it', async () => {
		served['/sitemap-index.xml'] = new TypeError('fetch failed');

		await expect(sampleFor('2000000001')).rejects.toThrow(
			`${SITE}/sitemap-index.xml could not be fetched`,
		);
	});

	test('a sitemap that names no pages fails the run', async () => {
		served['/sitemap-0.xml'] = '<urlset></urlset>';

		await expect(sampleFor('2000000001')).rejects.toThrow(
			`${SITE}/sitemap-index.xml names no pages`,
		);
	});

	test('the listings sitemap, which needs ballot, is not followed', async () => {
		served['/sitemap-index.xml'] = locs([
			'/sitemap-0.xml',
			'/sitemap-listings.xml',
		]);
		served['/sitemap-listings.xml'] = 503;

		const { sampled } = await sampleFor('2000000001');

		expect(sampled).toHaveLength(10);
	});
});
