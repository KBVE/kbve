import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** Picking a server you own, with ballot stubbed. */

const PAGE = '/servers/submit/';
const GUILD = '900000000000000001';
const ADD_URL = 'https://discord.com/oauth2/authorize?client_id=1';

const guild = (extra: Record<string, unknown> = {}) => ({
	id: GUILD,
	name: 'Our Guild',
	icon_url: null,
	member_count: 42,
	presence_count: 7,
	listed: false,
	mine: false,
	bot: true,
	bot_invite_url: null,
	...extra,
});

async function withGuilds(page: Page, guilds: unknown[]) {
	await signIn(page);
	await page.evaluate(() =>
		localStorage.setItem('kbve:oauth:token:discord', 'good'),
	);
	await page.addInitScript(() => {
		window.open = () => ({ close() {} }) as unknown as Window;
	});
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
	await page.route('**/api/v1/ballot/me/guilds', (route) =>
		route.fulfill({ json: { guilds } }),
	);
}

const pick = (page: Page) =>
	page.getByRole('button', { name: 'List this server' }).click();

test.describe('The server picker', () => {
	test('a listing of yours is managed; one held by someone else is taken over', async ({
		page,
	}) => {
		await withGuilds(page, [
			guild({
				id: '900000000000000002',
				name: 'Mine',
				listed: true,
				mine: true,
			}),
			guild({ listed: true }),
		]);
		let verified = false;
		await page.route(
			`**/api/v1/ballot/servers/${GUILD}/verify`,
			(route) => {
				verified = true;
				return route.fulfill({
					json: { success: true, server_id: GUILD },
				});
			},
		);
		await page.goto(PAGE);
		await expect(
			page.getByRole('link', { name: 'Manage in dashboard' }),
		).toHaveCount(1);
		await expect(page.getByText('Listed by another account')).toBeVisible();
		await page
			.getByRole('button', { name: 'Take over this listing' })
			.click();
		await page
			.getByRole('button', { name: 'Verify and take over' })
			.click();
		await expect(page.getByText('Our Guild is yours now')).toBeVisible();
		expect(verified).toBe(true);
	});

	test('taking over waits for the bot to arrive', async ({ page }) => {
		await withGuilds(page, [
			guild({ listed: true, bot: false, bot_invite_url: ADD_URL }),
		]);
		await page.route(`**/api/v1/ballot/me/guilds/${GUILD}/bot`, (route) =>
			route.fulfill({ json: { present: true } }),
		);
		await page.goto(PAGE);
		await page
			.getByRole('button', { name: 'Take over this listing' })
			.click();
		await page
			.getByRole('button', { name: 'Add the bot to Our Guild' })
			.click();
		await expect(
			page.getByRole('button', { name: 'Verify and take over' }),
		).toBeVisible();
	});

	test('a server listed mid-flow can still be verified over', async ({
		page,
	}) => {
		await withGuilds(page, [guild()]);
		await page.route('**/api/v1/ballot/servers', (route) =>
			route.fulfill({
				json: { success: false, message: 'Server already listed.' },
			}),
		);
		await page.route(`**/api/v1/ballot/servers/${GUILD}/verify`, (route) =>
			route.fulfill({ json: { success: true, server_id: GUILD } }),
		);
		await page.goto(PAGE);
		await pick(page);
		await page.locator('#sf-summary').fill('A guild for everyone');
		await page.getByRole('button', { name: 'List server' }).click();
		await expect(
			page.getByText('Someone has already listed'),
		).toBeVisible();
		await page.getByRole('button', { name: 'Verify ownership' }).click();
		await expect(
			page.getByRole('heading', {
				name: 'Our Guild is listed and verified.',
			}),
		).toBeVisible();
	});

	test('a bot short of a permission is not polled out of its popup', async ({
		page,
	}) => {
		await withGuilds(page, [guild()]);
		let polls = 0;
		await page.route(`**/api/v1/ballot/me/guilds/${GUILD}/bot`, (route) => {
			polls += 1;
			return route.fulfill({ json: { present: true } });
		});
		await page.route('**/api/v1/ballot/servers', (route) =>
			route.fulfill({
				status: 409,
				json: {
					success: false,
					error: 'The bot cannot make an invite in any channel.',
					bot_invite_url: ADD_URL,
					bot_present: true,
				},
			}),
		);
		await page.goto(PAGE);
		await pick(page);
		await page.locator('#sf-summary').fill('A guild for everyone');
		await page.getByRole('button', { name: 'List server' }).click();
		await page
			.getByRole('button', { name: 'Add the bot to Our Guild' })
			.click();
		await expect(page.getByText('Waiting for the bot')).toBeVisible();
		await page.waitForTimeout(2_500);
		await expect(page.getByText('Waiting for the bot')).toBeVisible();
		expect(polls).toBe(0);
		await page
			.getByRole('button', { name: "I've added it, check now" })
			.click();
		await expect(page.getByText('The bot is in Our Guild')).toBeVisible();
	});

	test('a bad paste left behind does not block the bot route', async ({
		page,
	}) => {
		await withGuilds(page, [guild()]);
		let body: Record<string, unknown> | null = null;
		await page.route('**/api/v1/ballot/servers', (route) => {
			body = route.request().postDataJSON();
			return route.fulfill({
				json: {
					success: true,
					server_id: GUILD,
					message: 'Listed and verified.',
				},
			});
		});
		await page.goto(PAGE);
		await pick(page);
		await page.getByRole('radio', { name: /Paste an invite/ }).check();
		await page.locator('#sf-invite').fill('x');
		await page.getByRole('radio', { name: /Make one for me/ }).check();
		await page.locator('#sf-summary').fill('A guild for everyone');
		await page.getByRole('button', { name: 'List server' }).click();
		await expect(
			page.getByRole('heading', {
				name: 'Our Guild is listed and verified.',
			}),
		).toBeVisible();
		expect(body).toMatchObject({ server_id: GUILD });
		expect(body).not.toHaveProperty('invite_code');
	});

	test('with no Discord linked it warns before leaving the account', async ({
		page,
	}) => {
		await signIn(page);
		await page.goto(PAGE);
		await expect(page.getByText('no Discord linked')).toBeVisible();
		await expect(
			page.getByRole('button', { name: 'Sign in with Discord' }),
		).toBeVisible();
		await page
			.getByRole('button', { name: /List with an invite link/ })
			.click();
		await expect(page.locator('#sf-invite')).toBeVisible();
	});

	test('an outage leaves the invite route open', async ({ page }) => {
		await signIn(page);
		await page.evaluate(() =>
			localStorage.setItem('kbve:oauth:token:discord', 'good'),
		);
		await page.route('**/api/v1/ballot/me/guilds', (route) =>
			route.fulfill({ status: 502, json: { error: 'Upstream error' } }),
		);
		await page.goto(PAGE);
		await expect(
			page.getByText('Your servers cannot be loaded'),
		).toBeVisible();
		await page
			.getByRole('button', { name: /List with an invite link/ })
			.click();
		await expect(page.locator('#sf-invite')).toBeVisible();
	});
});
