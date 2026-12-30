import { test, expect, type Page } from '@playwright/test';

const PAGE = '/legal/';

// The dev server and a build both keep a component's name in its file's.
const requestsFor = (page: Page, component: string) => {
	const urls: string[] = [];
	page.on('request', (r) => {
		if (r.url().includes(component)) urls.push(r.url());
	});
	return urls;
};

const ready = (page: Page) =>
	page
		.locator('html[data-auth-tone="anon"]')
		.waitFor({ state: 'attached', timeout: 60_000 });

const palette = (page: Page) =>
	page.getByRole('dialog', { name: 'KBVE search' });

test('the search palette loads on first use and keeps its keys', async ({
	page,
}) => {
	const requests = requestsFor(page, 'KbveSearchPalette');
	await page.goto(PAGE);
	await ready(page);
	expect(requests).toEqual([]);

	const input = page.getByPlaceholder('Search pages');
	for (const key of ['ControlOrMeta+k', '/']) {
		await page.keyboard.press(key);
		await expect(palette(page)).toBeVisible();
		await expect(input).toBeFocused();
		await page.keyboard.press('Escape');
		await expect(palette(page)).toBeHidden();
	}

	await page.locator('.knav__search-desktop').click();
	await expect(palette(page)).toBeVisible();
	await page.keyboard.press('ControlOrMeta+k');
	await expect(palette(page)).toBeHidden();
});

test('what is typed while the palette loads lands in its input', async ({
	page,
}) => {
	await page.route(/KbveSearchPalette/, async (r) => {
		await new Promise((done) => setTimeout(done, 1_000));
		await r.continue();
	});
	await page.goto(PAGE);
	await ready(page);
	await page.keyboard.type('/iron');
	const input = page.getByPlaceholder('Search pages');
	await expect(input).toBeFocused();
	await page.keyboard.type(' ore');
	await expect(input).toHaveValue('iron ore');
});

for (const route of ['/', '/itemdb/adamantine-ore/', '/project/api/', PAGE])
	test(`${route} loads no React for its frame`, async ({ page, request }) => {
		const html = await (await request.get(route)).text();
		const eager = [...html.matchAll(/<astro-island[^>]*>/g)].filter(
			([tag]) => !/client="visible"/.test(tag),
		);
		expect(eager).toEqual([]);

		const requests = requestsFor(page, 'mountIsland');
		await page.goto(route);
		await ready(page);
		expect(requests).toEqual([]);
	});

test('the first toast brings its container', async ({ page }) => {
	await page.goto(PAGE);
	await ready(page);
	await page.evaluate(() =>
		window.dispatchEvent(
			new CustomEvent('toast-added', {
				detail: { id: 'e2e', message: 'Saved', severity: 'success' },
			}),
		),
	);
	const toast = page.getByRole('alert').filter({ hasText: 'Saved' });
	await expect(toast).toBeVisible();
	await toast.getByRole('button', { name: 'Dismiss' }).click();
	await expect(toast).toBeHidden();
});

test('the site graph loads when the right sidebar opens', async ({ page }) => {
	const requests = requestsFor(page, 'SiteGraphHost');
	await page.goto(PAGE);
	await ready(page);
	expect(requests).toEqual([]);
	await page.locator('#sl-right-sidebar-collapse-btn').click();
	await expect(page.locator('.sg-container')).toBeVisible();
	await page.locator('#sl-right-sidebar-collapse-btn').click();
	await expect(page.locator('.sg-container')).toBeHidden();
});

test('a hidden bento card is restored from the dock', async ({
	page,
	baseURL,
}) => {
	// The cards frame other sites; none is needed here.
	await page.route('**/*', (r) =>
		new URL(r.request().url()).origin === new URL(baseURL!).origin
			? r.continue()
			: r.abort(),
	);
	await page.addInitScript(() =>
		localStorage.setItem('sl-right-sidebar-collapsed', 'false'),
	);
	await page.goto('/crypto/bitcoin/');
	const cards = page.locator('.bento-grid-react .bento-card');
	await expect(cards.first()).toBeAttached({ timeout: 60_000 });
	const before = await cards.count();
	await cards.first().locator('.bento-card-ctrl-hide').first().dispatchEvent('click');
	await expect(cards).toHaveCount(before - 1);
	await page.locator('[data-bento-dock] button[title^="Restore"]').click();
	await expect(cards).toHaveCount(before);
});
