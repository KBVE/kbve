import { test, expect, type Page } from '@playwright/test';

// The licence section is still changing shape, so these read each variant's
// own caption and the section by its heading, never its layout.
const variant = (page: Page, text: string | RegExp) =>
	page.locator('figure.ri-icon-variant').filter({
		has: page.locator('figcaption', { hasText: text }),
	});

const licenceSection = (page: Page) => page.getByRole('region', { name: 'Licence' });

test.describe('per-variant licences', () => {
	test('crown: Solar is CC BY and credits 480 Design', async ({ page }) => {
		await page.goto('/icons/crown/');
		const solar = page.locator('figure.ri-icon-variant[data-variant-label="Solar"] figcaption');
		await expect(solar).toContainText(/\bCC BY\b/);
		await expect(solar).toContainText('480 Design');
		await expect(licenceSection(page)).toContainText('480 Design');
	});

	test('crown: Lucide is ISC', async ({ page }) => {
		await page.goto('/icons/crown/');
		const lucide = variant(page, 'Lucide').locator('figcaption');
		await expect(lucide).toHaveCount(1);
		await expect(lucide).toContainText(/\bISC\b/);
		await expect(lucide).not.toContainText(/CC BY/);
	});

	test('broadsword credits Lorc of game-icons.net under CC BY 3.0', async ({ page }) => {
		await page.goto('/icons/broadsword/');
		const caption = page.locator('figure.ri-icon-variant figcaption').first();
		await expect(caption).toContainText('Lorc');
		await expect(caption).toContainText('game-icons.net');
		await expect(caption).toContainText('CC BY 3.0');
		const section = licenceSection(page);
		await expect(section).toContainText('Lorc');
		await expect(section).toContainText('CC BY 3.0');
	});
});
