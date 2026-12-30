import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** The staff queue, with ballot stubbed. */

const REPORTED = '900000000000000010';
const PENDING_BOT = '900000000000000011';

const queue = [
	{
		listing_id: REPORTED,
		kind: 'server',
		slug: 'bad-place',
		name: 'Bad Place',
		summary: 'Free nitro',
		icon_url: null,
		status: 1,
		verified_at: null,
		created_at: '2026-10-01T00:00:00+00:00',
		open_reports: 2,
		reasons: [1, 4],
		details: ['<b>links to a phishing page</b>'],
		first_report: '2026-10-29T00:00:00+00:00',
	},
	{
		listing_id: PENDING_BOT,
		kind: 'bot',
		slug: null,
		name: 'New Bot',
		summary: 'Does things',
		icon_url: null,
		status: 2,
		verified_at: null,
		created_at: '2026-10-30T00:00:00+00:00',
		open_reports: 0,
		reasons: [],
		details: [],
		first_report: null,
	},
];

async function asStaff(page: Page, staff = true) {
	await signIn(page);
	await page.route('**/api/v1/ballot/me', (route) =>
		route.fulfill({ json: { listings: [], votes: [], staff } }),
	);
}

test.describe('Staff', () => {
	test('anyone else is told it is staff only and the queue is never read', async ({
		page,
	}) => {
		await asStaff(page, false);
		let read = false;
		await page.route('**/api/v1/ballot/staff/**', (route) => {
			read = true;
			return route.abort();
		});
		await page.goto('/staff/');
		await expect(
			page.getByRole('heading', { name: 'Staff only.' }),
		).toBeVisible();
		expect(read).toBe(false);
	});

	test('a queue that is not live yet says so', async ({ page }) => {
		await asStaff(page);
		await page.route('**/api/v1/ballot/staff/queue', (route) =>
			route.fulfill({
				status: 503,
				json: { error: 'Not available yet' },
			}),
		);
		await page.goto('/staff/');
		await expect(
			page.getByText('The queue is not available yet'),
		).toBeVisible();
	});

	test('reports show their reasons and details as text', async ({ page }) => {
		await asStaff(page);
		await page.route('**/api/v1/ballot/staff/queue', (route) =>
			route.fulfill({ json: { queue } }),
		);
		await page.goto('/staff/');

		const item = page.locator(`[data-st-item="${REPORTED}"]`);
		await expect(item).toContainText('2 open reports');
		await expect(item).toContainText('Spam or fake');
		await expect(item).toContainText('Scam or phishing');
		await expect(item.locator('.st-details li')).toHaveText(
			'<b>links to a phishing page</b>',
		);
		await expect(
			item.getByRole('link', { name: 'Bad Place' }),
		).toHaveAttribute('href', '/s/bad-place/');

		const bot = page.locator(`[data-st-item="${PENDING_BOT}"]`);
		await expect(bot).toContainText('Waiting on approval');
		await expect(
			bot.getByRole('button', { name: 'Dismiss reports' }),
		).toHaveCount(0);
		await expect(
			bot.getByRole('link', { name: 'New Bot' }),
		).toHaveAttribute('href', `/s/${PENDING_BOT}/`);
	});

	test('approve, ban and feature send what staff chose', async ({ page }) => {
		await asStaff(page);
		await page.route('**/api/v1/ballot/staff/queue', (route) =>
			route.fulfill({ json: { queue } }),
		);
		const sent: { path: string; body: unknown }[] = [];
		await page.route('**/api/v1/ballot/staff/listings/**', (route) => {
			const req = route.request();
			sent.push({
				path: new URL(req.url()).pathname,
				body: req.postData() ? req.postDataJSON() : null,
			});
			return route.fulfill({
				json: { success: true, message: 'Status set.' },
			});
		});
		await page.goto('/staff/');

		const bot = page.locator(`[data-st-item="${PENDING_BOT}"]`);
		await bot.getByLabel('Note').fill('looks fine');
		await bot.getByRole('button', { name: 'Approve' }).click();
		await expect.poll(() => sent.length).toBe(1);

		const item = page.locator(`[data-st-item="${REPORTED}"]`);
		page.once('dialog', (d) => void d.dismiss());
		await item.getByRole('button', { name: 'Ban' }).click();
		page.once('dialog', (d) => void d.accept());
		await item.getByRole('button', { name: 'Ban' }).click();
		await expect.poll(() => sent.length).toBe(2);

		await item.getByRole('button', { name: 'Feature 7d' }).click();
		await expect(
			page.locator('.dsh-toast', { hasText: 'Bad Place: Status set.' }),
		).toBeVisible();
		await item.getByRole('button', { name: 'Dismiss reports' }).click();
		await expect.poll(() => sent.length).toBe(4);

		expect(sent[0]).toEqual({
			path: `/api/v1/ballot/staff/listings/${PENDING_BOT}/status`,
			body: { status: 1, note: 'looks fine' },
		});
		expect(sent[1]).toEqual({
			path: `/api/v1/ballot/staff/listings/${REPORTED}/status`,
			body: { status: 4 },
		});
		expect(sent[2]!.path).toBe(
			`/api/v1/ballot/staff/listings/${REPORTED}/feature`,
		);
		const until = Date.parse((sent[2]!.body as { until: string }).until);
		expect(Math.round((until - Date.now()) / 86_400_000)).toBe(7);
		expect(sent[3]).toEqual({
			path: `/api/v1/ballot/staff/listings/${REPORTED}/dismiss`,
			body: null,
		});
	});

	test('unfeature sends a null until', async ({ page }) => {
		await asStaff(page);
		await page.route('**/api/v1/ballot/staff/queue', (route) =>
			route.fulfill({ json: { queue } }),
		);
		let body: unknown = 'unset';
		await page.route(
			`**/api/v1/ballot/staff/listings/${REPORTED}/feature`,
			(route) => {
				body = route.request().postDataJSON();
				return route.fulfill({
					json: { success: true, message: 'No longer featured.' },
				});
			},
		);
		await page.goto('/staff/');
		const item = page.locator(`[data-st-item="${REPORTED}"]`);
		await item.getByRole('button', { name: 'Unfeature' }).click();
		await expect(page.locator('.dsh-toast-success')).toHaveText(
			'Bad Place: No longer featured.',
		);
		expect(body).toEqual({ until: null });
	});

	test('names are granted and reclaimed from the staff page', async ({
		page,
	}) => {
		await asStaff(page);
		await page.route('**/api/v1/ballot/staff/queue', (route) =>
			route.fulfill({ json: { queue: [] } }),
		);
		const sent: { path: string; body: unknown }[] = [];
		await page.route('**/api/v1/ballot/staff/vanities/**', (route) => {
			const req = route.request();
			sent.push({
				path: new URL(req.url()).pathname,
				body: req.postDataJSON(),
			});
			return route.fulfill({
				json: { success: true, message: 'Granted.' },
			});
		});
		await page.goto('/staff/');
		await expect(page.getByText('Nothing waiting')).toBeVisible();

		const names = page.locator('[data-st-vanity]');
		await names.getByLabel('Name').fill('KBVE');
		await names
			.getByLabel('Listing')
			.fill(`https://discord.sh/s/${REPORTED}/`);
		await names.getByRole('button', { name: 'Grant' }).click();
		await expect(
			page.locator('.dsh-toast-success', { hasText: 'kbve: Granted.' }),
		).toBeVisible();

		await names.getByRole('button', { name: 'Reclaim' }).click();
		await expect(page.locator('.dsh-toast-error')).toContainText(
			'Give a reason',
		);
		await names.getByLabel('Reason').fill('brand');
		page.once('dialog', (d) => void d.accept());
		await names.getByRole('button', { name: 'Reclaim' }).click();
		await expect.poll(() => sent.length).toBe(2);

		expect(sent[0]).toEqual({
			path: '/api/v1/ballot/staff/vanities/kbve/grant',
			body: { months: 12, listing_id: REPORTED },
		});
		expect(sent[1]).toEqual({
			path: '/api/v1/ballot/staff/vanities/kbve/reclaim',
			body: { reason: 'brand', reserve: true },
		});
	});
});
