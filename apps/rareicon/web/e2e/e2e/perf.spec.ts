import { test, expect } from '@playwright/test';

/**
 * The landing page used to cost 3.7MB on first load: the nav hydrated React
 * and booted the Supabase gateway on every page to decide whether to say
 * "Sign In", and the hero's YouTube background loaded during page load.
 *
 * These assert the shape of the fix, not a byte count -- a budget in kilobytes
 * would fail on a dependency bump and teach everyone to raise it.
 */

const AUTH_STACK = /client\.[^/]*\.js|supabase|supa\.[^/]*\.js|react-dom/;

test.describe('landing page load', () => {
	test('a visitor with no session never requests the auth stack', async ({
		page,
	}) => {
		const requested: string[] = [];
		page.on('request', (r) => requested.push(r.url()));

		await page.goto('/', { waitUntil: 'load' });
		await page.waitForTimeout(2000);

		expect(requested.filter((u) => AUTH_STACK.test(u))).toEqual([]);
		await expect(page.locator('.ri-nav-signin').first()).toBeVisible();
	});

	test('the hero video loads after the page does, not during it', async ({
		page,
	}) => {
		let loaded = false;
		const beforeLoad: string[] = [];
		page.on('request', (r) => {
			if (!loaded && /youtube|googlevideo|doubleclick/.test(r.url())) {
				beforeLoad.push(r.url());
			}
		});
		page.on('load', () => {
			loaded = true;
		});

		await page.goto('/', { waitUntil: 'load' });
		expect(beforeLoad).toEqual([]);
	});

	test('reduced motion gets no video player at all', async ({ browser }) => {
		const context = await browser.newContext({ reducedMotion: 'reduce' });
		const page = await context.newPage();
		const thirdParty: string[] = [];
		page.on('request', (r) => {
			if (/youtube|googlevideo|doubleclick/.test(r.url())) {
				thirdParty.push(r.url());
			}
		});

		await page.goto('/', { waitUntil: 'load' });
		await page.waitForTimeout(3000);

		expect(thirdParty).toEqual([]);
		await context.close();
	});

	test('fonts are served from this origin', async ({ page }) => {
		await page.goto('/', { waitUntil: 'load' });
		const hrefs = await page
			.locator('link[rel="preload"][as="font"]')
			.evaluateAll((els) =>
				els.map((e) => (e as HTMLLinkElement).getAttribute('href')),
			);

		expect(hrefs.length).toBeGreaterThan(0);
		for (const href of hrefs) expect(href).toMatch(/^\/_astro\/fonts\//);
		expect(await page.content()).not.toContain('fonts.googleapis.com');
	});
});

test.describe('icon catalog page', () => {
	test('ships a first screen, not the whole catalog, in its HTML', async ({
		request,
	}) => {
		const html = await (await request.get('/icons/')).text();

		// The catalog used to ride along as escaped JSON in an island's props,
		// all 1252 of them. What stays is the screen the server rendered.
		expect(html.length).toBeLessThan(600_000);
		expect(html.split('&quot;previewSvg&quot;').length - 1).toBeLessThan(
			100,
		);
		expect(html).toContain('/api/icons/browse.json');
	});

	test('search runs over every term once the catalog lands', async ({
		page,
	}) => {
		await page.goto('/icons/');
		const count = page.locator('.ri-icons-browser__count');
		await expect(count).toContainText('1252 terms', { timeout: 15000 });

		await page.locator('.ri-icons-browser__search').fill('sword');
		await expect(count).toContainText('/ 1252 terms');
		await expect(count).not.toContainText('1252 / 1252');
	});
});
