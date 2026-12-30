import { test, expect, type APIRequestContext, type Page } from '@playwright/test';

const SITE = 'https://rareicon.com';

const meta = (page: Page, selector: string) => page.locator(selector).getAttribute('content');

// The sitemap names pages on the live origin; this reads them back off the
// server under test.
const local = (url: string) => new URL(url).pathname;

const locs = async (request: APIRequestContext, path: string): Promise<string[]> => {
	const response = await request.get(path);
	expect(response.status(), `${path}`).toBe(200);
	return [...(await response.text()).matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
};

test.describe('landing SEO', () => {
	test('one title of its own and the canonical origin', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('head > title')).toHaveCount(1);
		const title = await page.title();
		expect(title).toMatch(/RareIcon/);
		await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', `${SITE}/`);

		for (const other of ['/play/', '/steam/', '/press/']) {
			await page.goto(other);
			expect(await page.title(), `${other} shares the landing's title`).not.toBe(title);
		}
	});

	test('og:image is the 1200x630 card', async ({ page }) => {
		await page.goto('/');
		expect(await meta(page, 'meta[property="og:image"]')).toBe(`${SITE}/og.png`);
		expect(await meta(page, 'meta[property="og:image:width"]')).toBe('1200');
		expect(await meta(page, 'meta[property="og:image:height"]')).toBe('630');
	});

	test('one JSON-LD graph, with a VideoGame that claims no rating or price', async ({ page }) => {
		await page.goto('/');
		const blocks = page.locator('script[type="application/ld+json"]');
		await expect(blocks).toHaveCount(1);
		const data = JSON.parse((await blocks.textContent()) ?? '');
		const graph: Record<string, unknown>[] = data['@graph'];
		expect(Array.isArray(graph)).toBe(true);
		const game = graph.find((node) => node['@type'] === 'VideoGame');
		expect(game, 'no VideoGame in @graph').toBeDefined();
		// Rich results need a real rating and a real price; neither exists yet.
		expect(game).not.toHaveProperty('aggregateRating');
		const offers = (game!['offers'] ?? []) as Record<string, unknown> | Record<string, unknown>[];
		for (const offer of [offers].flat()) {
			expect(offer).not.toHaveProperty('price');
		}
	});
});

test.describe('page indexing', () => {
	test('/play/ is indexable, titled and canonical', async ({ page }) => {
		await page.goto('/play/');
		await expect(page).toHaveTitle('Play RareIcon free in your browser');
		await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', `${SITE}/play/`);
		const robots = page.locator('meta[name="robots"]');
		for (const content of await robots.evaluateAll((els) => els.map((e) => e.getAttribute('content') ?? ''))) {
			expect(content).not.toMatch(/noindex/i);
		}
	});

	test('/auth/logout/ is kept out of the index', async ({ page }) => {
		await page.goto('/auth/logout/');
		expect(await meta(page, 'meta[name="robots"]')).toMatch(/noindex/i);
	});

	test('the sitemap lists /play/ and nothing under /auth/', async ({ request }) => {
		const children = await locs(request, '/sitemap-index.xml');
		expect(children.length).toBeGreaterThan(0);
		const pages = (await Promise.all(children.map((c) => locs(request, local(c))))).flat();
		expect(pages).toContain(`${SITE}/play/`);
		expect(pages.filter((p) => local(p).startsWith('/auth/'))).toEqual([]);
	});

	test('two icon pages carry their own "<Name> icon:" titles', async ({ page }) => {
		const titles: string[] = [];
		for (const [path, name] of [
			['/icons/crown/', 'Crown'],
			['/icons/broadsword/', 'Broadsword'],
		]) {
			await page.goto(path);
			const title = await page.title();
			expect(title).toMatch(new RegExp(`^${name} icon: \\S`));
			titles.push(title);
		}
		expect(titles[0]).not.toBe(titles[1]);
	});
});

test.describe('og card', () => {
	test('/og.png is a 1200x630 PNG', async ({ request }) => {
		const response = await request.get('/og.png');
		expect(response.status()).toBe(200);
		expect(response.headers()['content-type']).toMatch(/^image\/png/);
		const bytes = await response.body();
		expect(bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBe(true);
		// IHDR is always the first chunk: length(4) type(4) then width and height.
		expect(bytes.subarray(12, 16).toString('ascii')).toBe('IHDR');
		expect(bytes.readUInt32BE(16)).toBe(1200);
		expect(bytes.readUInt32BE(20)).toBe(630);
	});
});

test.describe('header', () => {
	test('the source link is the GitLab workspace', async ({ page }) => {
		await page.goto('/');
		await expect(page.locator('header a[href="https://github.com/KBVE/kbve"]').first()).toBeVisible();
	});

	test('Play in the nav goes to /play/', async ({ page }) => {
		await page.goto('/');
		const play = page.locator('header').getByRole('link', { name: 'Play', exact: true });
		await expect(play).toHaveAttribute('href', '/play/');
	});
});
