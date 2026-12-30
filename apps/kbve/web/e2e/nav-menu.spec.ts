import { test, expect, type Page } from '@playwright/test';

const MENUS = ['Dashboard menu', 'Applications and projects menu', 'Gaming menu'];
const PAGE = '/legal/';

const menu = (page: Page, label: string) => {
	const root = page.locator('.dnav', {
		has: page.locator(`.dnav__trigger[aria-label="${label}"]`),
	});
	return {
		trigger: root.locator('.dnav__trigger'),
		panel: root.locator('.dnav__panel'),
	};
};

test('the menus are in the page as served, staff links hidden', async ({
	request,
}) => {
	const html = await (await request.get(PAGE)).text();
	expect(html.match(/class="dnav__panel"/g)).toHaveLength(MENUS.length);
	expect(html).toMatch(/<a[^>]*href="\/dashboard\/argo\/"[^>]*\shidden/);
	expect(html).not.toMatch(/component-export="?[^>]*NavMenu/);
});

test.describe('touch', () => {
	test.use({
		viewport: { width: 820, height: 900 },
		hasTouch: true,
		isMobile: true,
	});

	for (const label of MENUS)
		test(`${label} opens right after load`, async ({ page }) => {
			await page.goto(PAGE);
			const { trigger, panel } = menu(page, label);
			await trigger.tap();
			await expect(panel).toBeVisible();
			await expect(trigger).toHaveAttribute('aria-expanded', 'true');
			await page.keyboard.press('Escape');
			await expect(panel).toBeHidden();
		});
});

test.describe('a phone', () => {
	test.use({
		viewport: { width: 390, height: 844 },
		hasTouch: true,
		isMobile: true,
	});

	test('gets one drawer carrying every menu', async ({ page }) => {
		await page.goto(PAGE);
		await expect(menu(page, 'Gaming menu').trigger).toBeHidden();

		const { trigger, panel } = menu(page, 'Dashboard menu');
		await trigger.tap();
		await expect(panel).toBeVisible();
		await expect
			.poll(async () => (await panel.boundingBox())?.x)
			.toBe(0);
		await panel
			.locator('.dnav__phone > .dnav__group > button', {
				hasText: 'Gaming',
			})
			.tap();
		await expect(panel.locator('a[href="/arcade/"]')).toBeVisible();
		await panel.locator('.dnav__panel-close').tap();
		await expect(panel).toBeHidden();
	});
});

test('hover opens a menu and its branch, and leaving closes it', async ({
	page,
}) => {
	await page.goto(PAGE);
	for (const label of MENUS) {
		const { trigger, panel } = menu(page, label);
		await trigger.hover();
		await expect(panel).toBeVisible();
	}
	const { panel } = menu(page, 'Gaming menu');
	await panel.locator('button', { hasText: 'Databases' }).hover();
	await expect(panel.locator('a[href="/itemdb/"]')).toBeVisible();
	await page.mouse.move(5, 700);
	await expect(panel).toBeHidden();
});

test('an anonymous visitor never sees a staff link', async ({ page }) => {
	await page.goto(PAGE);
	const { trigger, panel } = menu(page, 'Dashboard menu');
	await trigger.hover();
	await expect(panel).toBeVisible();
	const staff = panel.locator('[data-nav-staff]');
	expect(await staff.count()).toBeGreaterThan(0);
	for (const row of await staff.all()) await expect(row).toBeHidden();

	await page
		.locator('html[data-auth-tone="anon"]')
		.waitFor({ state: 'attached', timeout: 60_000 });
	for (const row of await staff.all()) await expect(row).toBeHidden();
});
