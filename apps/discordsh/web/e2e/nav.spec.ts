import { test, expect } from '@playwright/test';

/**
 * The header is markup and CSS. What is asserted here is not the styling but
 * the two properties that made it worth rewriting: it works with no JavaScript,
 * and it costs no React.
 */

test.describe('Nav: works without JavaScript', () => {
	// reducedMotion because the component honours it: the drawer is then there
	// or not, with no slide to catch mid-flight. Without it this test is a race
	// against a 300ms transition that loses under parallel load.
	test.use({
		javaScriptEnabled: false,
		reducedMotion: 'reduce',
		viewport: { width: 390, height: 844 },
	});

	test('the drawer opens, lists the nav, and closes', async ({ page }) => {
		await page.goto('/guides/getting-started/');

		const panel = page.locator('#nav-drawer-panel');
		await expect(panel).toBeHidden();

		await page.locator('label.hamburger-btn').click();
		await expect(panel).toBeVisible();

		// The drawer and the desktop row come from the same list, so this is also
		// the check that they cannot drift apart again.
		const hrefs = await panel
			.locator('a')
			.evaluateAll((els) => els.map((el) => el.getAttribute('href')));
		expect(hrefs).toEqual([
			'/',
			'/guides/getting-started/',
			'/chat/',
			'/dashboard/',
			'/discord/',
		]);

		// A plain click, which is the point: this failed until the drawer was
		// moved out from under Starlight's fixed menu button, and it is the
		// regression worth holding.
		await page.locator('label.drawer-close').click();
		await expect(panel).toBeHidden();
	});

	test('every link in the drawer resolves', async ({ page, request }) => {
		await page.goto('/');
		const hrefs = await page
			.locator('#nav-drawer-panel a')
			.evaluateAll((els) =>
				els.map((el) => el.getAttribute('href') ?? ''),
			);

		for (const href of hrefs) {
			const response = await request.get(href);
			expect(response.status(), `${href} should resolve`).toBe(200);
		}
	});
});

test.describe('Nav: costs no React', () => {
	test('a docs page loads no framework runtime', async ({ page }) => {
		const scripts: string[] = [];
		page.on('response', (response) => {
			const path = new URL(response.url()).pathname;
			if (path.endsWith('.js')) scripts.push(path);
		});

		await page.goto('/guides/getting-started/', {
			waitUntil: 'networkidle',
		});

		// The auth island is behind a click and a stored session, and this page
		// has neither. React arriving here again means something in the header
		// went back to hydrating on load.
		const react = scripts.filter((path) => /client\.|react-dom/.test(path));
		expect(
			react,
			`unexpected framework chunks: ${react.join(', ')}`,
		).toHaveLength(0);
	});

	// A budget rather than a list: what matters is that the chrome of a content
	// page stays cheap, whichever file happens to carry it. Before the header and
	// the footer tooltip were rewritten this page pulled 230KB brotli of
	// JavaScript -- React, @kbve/astro and @kbve/droid -- to render links and
	// hover cards.
	test('a docs page stays under its script budget', async ({ page }) => {
		let bytes = 0;
		page.on('response', async (response) => {
			if (!new URL(response.url()).pathname.endsWith('.js')) return;
			try {
				bytes += (await response.body()).byteLength;
			} catch {
				// A response whose body is gone by the time this runs is one
				// that did not reach the page either.
			}
		});

		await page.goto('/guides/getting-started/', {
			waitUntil: 'networkidle',
		});

		expect(bytes, `uncompressed JS on a docs page: ${bytes}B`).toBeLessThan(
			32 * 1024,
		);
	});

	test('the active item is marked for assistive tech', async ({ page }) => {
		await page.goto('/guides/getting-started/');
		await expect(
			page.locator('.desktop-links a[aria-current="page"]'),
		).toHaveAttribute('href', '/guides/getting-started/');
	});

	test('the bar leaves home to the logo and labels the rest', async ({
		page,
	}) => {
		await page.goto('/');
		const labels = await page
			.locator('.desktop-links a')
			.evaluateAll((els) => els.map((el) => el.textContent?.trim()));
		expect(labels).toEqual(['Docs', 'Chat', 'Dashboard']);
	});
});

test.describe('Footer tooltips are CSS', () => {
	// No JavaScript, because that is the claim: the hover card used to be a
	// nanostore subscription per instance.
	test.use({ javaScriptEnabled: false });

	test('a social tooltip opens on hover and closes on leave', async ({
		page,
	}) => {
		await page.goto('/guides/getting-started/');

		const root = page.locator('[data-stt-root]').first();
		const panel = root.locator('[data-stt-panel]');
		// Opacity, not geometry: the panel is always laid out and is hidden by
		// being transparent and unhittable, which is what lets it transition.
		const opacity = () =>
			panel.evaluate((el) => getComputedStyle(el).opacity);

		expect(await opacity()).toBe('0');

		await root.hover();
		await expect.poll(opacity).toBe('1');

		await page.locator('h1').first().hover();
		await expect.poll(opacity).toBe('0');
	});
});

test.describe('Footer tooltips with the script', () => {
	test('a hovered tooltip opens, and Escape closes it', async ({ page }) => {
		// The privacy notice would cover the icon.
		await page.addInitScript(() =>
			localStorage.setItem('dsh:privacy-notice', '1'),
		);
		await page.goto('/guides/getting-started/');

		const root = page.locator('[data-stt-root]').first();
		const panel = root.locator('[data-stt-panel]');
		await expect(root).toHaveAttribute('data-stt-live', '');
		await root.hover();
		await expect(panel).toHaveCSS('opacity', '1');

		// Still hovered and focused, so CSS alone would hold it open.
		await root.locator('[data-stt-trigger]').focus();
		await page.keyboard.press('Escape');
		await expect(panel).toHaveCSS('opacity', '0');
	});
});
