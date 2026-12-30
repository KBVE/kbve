import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/**
 * The profile is kbve-profile's, read from kbve.com; these pin what discord.sh
 * does with each answer, with that service stubbed.
 */

test.describe('Profile', () => {
	test('signed out, it asks for a sign-in and calls nobody', async ({
		page,
	}) => {
		let called = false;
		for (const url of [
			'https://kbve.com/api/v1/profile/**',
			'**/api/v1/ballot/me',
		]) {
			await page.route(url, (route) => {
				called = true;
				return route.abort();
			});
		}

		await page.goto('/profile/');
		const anon = page.locator('[data-pf="anon"]');
		await expect(anon).toBeVisible();
		await expect(anon.locator('button[data-nav-auth]')).toBeVisible();
		await expect(page.locator('[data-pf="loading"]')).toBeHidden();
		expect(called).toBe(false);
	});

	test('the page renders dark whatever the system asks for', async ({
		page,
	}) => {
		await page.emulateMedia({ colorScheme: 'light' });
		await page.goto('/profile/');
		await expect(page.locator('html')).toHaveAttribute(
			'data-theme',
			'dark',
		);
	});
});

async function signedInProfile(page: Page) {
	await signIn(page);
	await page.route('https://kbve.com/api/v1/profile/me', (route) =>
		route.fulfill({ json: { profile_exists: true, username: 'alap' } }),
	);
	await page.route('**/api/v1/ballot/me', (route) =>
		route.fulfill({ json: { listings: [], votes: [], staff: false } }),
	);
}

test.describe('Profile favorites', () => {
	test('lists favorites and removes one', async ({ page }) => {
		await signedInProfile(page);
		await page.route('**/api/v1/ballot/favorites', (route) =>
			route.fulfill({
				json: {
					favorites: [
						{
							listing_id: '900000000000000001',
							listings: {
								listing_id: '900000000000000001',
								kind: 'server',
								slug: 'our-guild',
								name: 'Our Guild',
								summary: 'A guild',
								icon_url: null,
								status: 1,
							},
						},
					],
				},
			}),
		);
		let body: unknown = null;
		await page.route(
			'**/api/v1/ballot/listings/900000000000000001/favorite',
			(route) => {
				body = route.request().postDataJSON();
				return route.fulfill({
					json: { success: true, message: 'Removed from favorites.' },
				});
			},
		);
		await page.goto('/profile/');

		const block = page.locator('[data-pf-favorites]');
		await expect(
			block.getByRole('link', { name: 'Our Guild' }),
		).toHaveAttribute('href', '/s/our-guild/');
		await block
			.getByRole('button', { name: 'Remove Our Guild from favorites' })
			.click();
		await expect(block.locator('[data-pf-favorites-empty]')).toBeVisible();
		expect(body).toEqual({ on: false });
	});

	test('the section stays hidden until favorites are live', async ({
		page,
	}) => {
		await signedInProfile(page);
		await page.route('**/api/v1/ballot/favorites', (route) =>
			route.fulfill({
				status: 503,
				json: { error: 'Not available yet' },
			}),
		);
		await page.goto('/profile/');
		await expect(
			page.getByRole('heading', { name: 'Your votes' }),
		).toBeVisible();
		await expect(page.locator('[data-pf-favorites]')).toBeHidden();
	});
});

test.describe('Profile wallet', () => {
	test('shows the credits and khash kbve.com holds', async ({ page }) => {
		await signedInProfile(page);
		let auth: string | undefined;
		await page.route(
			'https://kbve.com/api/v1/wallet/me/balance',
			(route) => {
				auth = route.request().headers()['authorization'];
				return route.fulfill({
					json: {
						account_id: 'a1',
						credits: 12500,
						khash: 42,
						updated_at: '2026-10-31T10:00:00+00:00',
					},
				});
			},
		);
		await page.goto('/profile/');
		const wallet = page.locator('[data-pf-wallet]');
		await expect(wallet.locator('[data-pf-credits]')).toHaveText('12,500');
		await expect(wallet.locator('[data-pf-khash]')).toHaveText('42');
		await expect(
			wallet.getByRole('link', {
				name: 'Coupons and history on kbve.com',
			}),
		).toHaveAttribute('href', 'https://kbve.com/@alap');
		expect(auth).toMatch(/^Bearer /);
	});

	test('says so when the wallet cannot be read', async ({ page }) => {
		await signedInProfile(page);
		await page.route('https://kbve.com/api/v1/wallet/me/balance', (route) =>
			route.fulfill({ status: 503, json: { error: 'down' } }),
		);
		await page.goto('/profile/');
		const wallet = page.locator('[data-pf-wallet]');
		await expect(
			wallet.getByText('Your wallet cannot be shown right now.'),
		).toBeVisible();
		await expect(wallet.locator('.pf-wallet-stats')).toBeHidden();
		await expect(page.locator('[data-pf="card"]')).toBeVisible();
	});
});
