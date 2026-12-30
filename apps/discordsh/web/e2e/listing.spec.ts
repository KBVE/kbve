import { test, expect } from '@playwright/test';
import { openPasteForm, signIn } from './session';

/** Listing and editing a server, with ballot stubbed. */

const LISTING = '900000000000000001';

const mine = (extra: Record<string, unknown> = {}) => ({
	listing_id: LISTING,
	kind: 'server',
	slug: null,
	name: 'Our Guild',
	summary: 'A guild',
	description: null,
	icon_url: null,
	banner_url: 'https://example.com/b.png',
	categories: [1],
	tags: ['chill'],
	invite_code: 'ours',
	vote_count: 7,
	status: 2,
	verified_at: null,
	created_at: '2026-10-29T10:00:00+00:00',
	latest_month: [],
	...extra,
});

test.describe('Listing a server', () => {
	test('signed out, the form asks for a sign-in first', async ({ page }) => {
		await page.goto('/servers/submit/');
		await expect(
			page.getByRole('button', { name: 'Sign in', exact: true }).last(),
		).toBeVisible();
		await expect(page.locator('#sf-invite')).toHaveCount(0);
	});

	test('a pasted invite link is checked and fills in the name', async ({
		page,
	}) => {
		await signIn(page);
		const asked: string[] = [];
		await page.route('**/api/v1/ballot/invites/*', (route) => {
			asked.push(new URL(route.request().url()).pathname);
			return route.fulfill({
				json: {
					server_id: LISTING,
					name: 'Our Guild',
					icon_url: null,
					member_count: 42,
				},
			});
		});
		await openPasteForm(page);
		await page.locator('#sf-invite').fill('https://discord.gg/ours?x=1');
		await page.locator('#sf-summary').click();

		await expect(page.locator('[data-sf-preview]')).toContainText(
			'42 members',
		);
		await expect(page.locator('#sf-name')).toHaveValue('Our Guild');
		expect(asked).toEqual(['/api/v1/ballot/invites/ours']);
	});

	// The form mounts its captcha only once the sign-in check is done, which
	// can be after hCaptcha has loaded: it was "hCaptcha not ready".
	test('a server is listed through the captcha', async ({ page }) => {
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
		await page.route('**/api/v1/ballot/invites/*', (route) =>
			route.fulfill({
				json: {
					server_id: LISTING,
					name: 'Our Guild',
					icon_url: null,
					member_count: 42,
				},
			}),
		);
		let body: Record<string, unknown> | null = null;
		await page.route('**/api/v1/ballot/servers', (route) => {
			body = route.request().postDataJSON();
			return route.fulfill({
				json: { success: true, server_id: LISTING, message: 'ok' },
			});
		});
		await openPasteForm(page);
		await page.locator('#sf-invite').fill('discord.gg/ours');
		await page.locator('#sf-summary').click();
		await expect(page.locator('#sf-name')).toHaveValue('Our Guild');
		await page.locator('#sf-summary').fill('A guild for everyone');
		await page.getByRole('button', { name: 'List server' }).click();

		await expect(page.locator('.sf-result-ok')).toHaveText(
			'Listed. It is in the directory now.',
		);
		await expect(page.locator('.dsh-toast-success')).toHaveText(
			'Listed. It is in the directory now.',
		);
		expect(body).toMatchObject({
			invite_code: 'ours',
			captcha_token: 'captcha-ok',
		});
	});
});

test.describe('Dashboard', () => {
	test('signed out, it asks for a sign-in', async ({ page }) => {
		await page.goto('/dashboard/');
		await expect(page.getByText('You are not signed in')).toBeVisible();
	});

	test('before the listings migration it says so', async ({ page }) => {
		await signIn(page);
		await page.route('**/api/v1/ballot/me', (route) =>
			route.fulfill({ status: 502, json: { error: 'Upstream error' } }),
		);
		await page.goto('/dashboard/');
		await expect(
			page.getByText('Your servers cannot be shown right now'),
		).toBeVisible();
	});

	test('an owner edits a listing in place', async ({ page }) => {
		await signIn(page);
		let saved: Record<string, unknown> | null = null;
		await page.route('**/api/v1/ballot/me', (route) =>
			route.fulfill({
				json: {
					listings: [
						mine(saved ? { summary: saved['summary'] } : {}),
					],
					votes: [],
				},
			}),
		);
		await page.route(`**/api/v1/ballot/servers/${LISTING}`, (route) => {
			expect(route.request().method()).toBe('PUT');
			saved = route.request().postDataJSON();
			return route.fulfill({
				json: {
					success: true,
					server_id: LISTING,
					message: 'Server updated.',
				},
			});
		});
		await page.goto('/dashboard/');

		const item = page.locator(`[data-db-listing="${LISTING}"]`);
		await expect(item).toContainText('Pending');
		await expect(item).toContainText('Not verified');
		await expect(
			item.getByRole('button', { name: 'Verify' }),
		).toBeVisible();

		await item.getByRole('button', { name: 'Edit' }).click();
		await expect(item.locator('#sf-invite')).toHaveValue('ours');
		await item.locator('#sf-summary').fill('Still a guild');
		await item.getByRole('button', { name: 'Save changes' }).click();

		await expect(item.getByRole('status')).toHaveText('Saved.');
		await expect(item.locator('.db-summary')).toHaveText('Still a guild');
		expect(saved).toMatchObject({
			name: 'Our Guild',
			summary: 'Still a guild',
			invite_code: 'ours',
			banner_url: 'https://example.com/b.png',
			categories: [1],
			tags: ['chill'],
		});
		expect(saved).not.toHaveProperty('icon_url');
	});

	test('verifying without the bot offers its invite', async ({ page }) => {
		await signIn(page);
		await page.route('**/api/v1/ballot/me', (route) =>
			route.fulfill({ json: { listings: [mine()], votes: [] } }),
		);
		await page.route(
			`**/api/v1/ballot/servers/${LISTING}/verify`,
			(route) =>
				route.fulfill({
					status: 409,
					json: {
						success: false,
						error: 'Add the discord.sh bot to your server, then verify again.',
						bot_invite_url:
							'https://discord.com/oauth2/authorize?client_id=1',
					},
				}),
		);
		await page.goto('/dashboard/');
		await page.getByRole('button', { name: 'Verify' }).click();
		await expect(
			page.getByRole('link', { name: 'Add the bot to your server' }),
		).toHaveAttribute('href', /client_id=1/);
	});
});

test.describe('The description box', () => {
	test('previews its formatting', async ({ page }) => {
		await signIn(page);
		await openPasteForm(page);
		await expect(page.getByText('Formatting: **bold**')).toBeVisible();
		await page
			.locator('#sf-description')
			.fill('Come for **movies**\n- Fridays\n- Sundays');
		await page.getByRole('button', { name: 'Preview' }).click();
		const preview = page.locator('[data-md-preview]');
		await expect(preview.locator('strong')).toHaveText('movies');
		await expect(preview.locator('li')).toHaveText(['Fridays', 'Sundays']);
		await page.getByRole('button', { name: 'Hide preview' }).click();
		await expect(preview).toHaveCount(0);
	});
});
