import { test, expect } from '@playwright/test';
import { signIn } from './session';

/** Listing a bot, with ballot and hCaptcha stubbed. */

const BOT = '900000000000000002';

test.describe('Listing a bot', () => {
	test('signed out, the form asks for a sign-in first', async ({ page }) => {
		await page.goto('/bots/submit/');
		await expect(
			page.getByRole('button', { name: 'Sign in', exact: true }).last(),
		).toBeVisible();
		await expect(page.locator('#bf-bot_id')).toHaveCount(0);
	});

	test('a bad ID is refused before anything is sent', async ({ page }) => {
		await signIn(page);
		let sent = false;
		await page.route('**/api/v1/ballot/bots', (route) => {
			sent = true;
			return route.abort();
		});
		await page.goto('/bots/submit/');
		await page.locator('#bf-bot_id').fill('123');
		await page.locator('#bf-summary').fill('Helps');
		await page.getByRole('button', { name: 'Submit bot' }).click();
		await expect(page.getByText('17-20 digits')).toBeVisible();
		expect(sent).toBe(false);
	});

	test('a submitted bot waits on staff', async ({ page }) => {
		await signIn(page);
		await page.route('https://js.hcaptcha.com/**', (route) =>
			route.fulfill({
				contentType: 'text/javascript',
				body: `window.hcaptcha = {
					render: () => 'w',
					execute: async () => ({ response: 'captcha-ok' }),
					reset: () => {},
					remove: () => {},
				};`,
			}),
		);
		let body: Record<string, unknown> | null = null;
		await page.route('**/api/v1/ballot/bots', (route) => {
			expect(route.request().method()).toBe('POST');
			body = route.request().postDataJSON();
			return route.fulfill({
				json: {
					success: true,
					bot_id: BOT,
					message: 'Bot submitted. Staff will review it.',
				},
			});
		});
		await page.goto('/bots/submit/');
		await page.locator('#bf-bot_id').fill(BOT);
		await page.locator('#bf-summary').fill('Helps');
		await page.getByRole('button', { name: 'Programming' }).click();
		await page.locator('#bf-tags_input').fill('Utility, mod');
		await page.locator('#bf-slug').fill('helper');
		await page.locator('#bf-language').selectOption('en');
		await page
			.locator('#bf-support_invite')
			.fill('https://discord.gg/help');
		await page.locator('#bf-website_url').fill('https://helper.example');
		await page.getByRole('button', { name: 'Submit bot' }).click();

		const status = page.getByRole('status');
		await expect(status).toContainText('Staff review every bot');
		await expect(status.getByRole('link')).toHaveAttribute(
			'href',
			'/dashboard/',
		);
		expect(body).toEqual({
			bot_id: BOT,
			summary: 'Helps',
			categories: [8],
			tags: ['utility', 'mod'],
			slug: 'helper',
			language: 'en',
			support_invite: 'help',
			website_url: 'https://helper.example',
			captcha_token: 'captcha-ok',
		});
	});

	test('a refusal shows the database message', async ({ page }) => {
		await signIn(page);
		await page.route('https://js.hcaptcha.com/**', (route) =>
			route.fulfill({
				contentType: 'text/javascript',
				body: `window.hcaptcha = { render: () => 'w', execute: async () => ({ response: 't' }), reset() {}, remove() {} };`,
			}),
		);
		await page.route('**/api/v1/ballot/bots', (route) =>
			route.fulfill({
				status: 400,
				json: {
					success: false,
					message: 'That ID is not a Discord bot.',
				},
			}),
		);
		await page.goto('/bots/submit/');
		await page.locator('#bf-bot_id').fill(BOT);
		await page.locator('#bf-summary').fill('Helps');
		await page.getByRole('button', { name: 'Submit bot' }).click();
		await expect(page.getByRole('status')).toHaveText(
			'That ID is not a Discord bot.',
		);
	});
});
