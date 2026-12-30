import { test, expect } from '@playwright/test';

const PAGE = '/legal/';

test('the profile trigger is html and the sheet loads on first click', async ({
	page,
	request,
}) => {
	const html = await (await request.get(PAGE)).text();
	expect(html).toContain('id="knav-profile-trigger"');
	expect(html).not.toMatch(/component-export="?[^>]*ReactNav/);

	await page.goto(PAGE);
	await page
		.locator('html[data-auth-tone="anon"]')
		.waitFor({ state: 'attached', timeout: 60_000 });
	await expect(page.locator('#knav-profile-sheet')).toHaveCount(0);

	const trigger = page.locator('#knav-profile-trigger');
	await trigger.click();
	const sheet = page.getByRole('dialog', { name: 'Account' });
	await expect(sheet).toBeVisible();
	await expect(trigger).toHaveAttribute('aria-expanded', 'true');

	await sheet.getByRole('button', { name: 'Sign In' }).click();
	const signIn = page.getByRole('dialog', { name: 'Sign in' });
	await expect(signIn).toBeVisible();
	await signIn.getByRole('button', { name: 'Close' }).click();
	await expect(signIn).toBeHidden();

	await trigger.click();
	await expect(sheet).toBeVisible();
	await page.keyboard.press('Escape');
	await expect(sheet).toBeHidden();
	await expect(trigger).toHaveAttribute('aria-expanded', 'false');
});
