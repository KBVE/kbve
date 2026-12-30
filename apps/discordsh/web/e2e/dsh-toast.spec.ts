import { test, expect, type Page } from '@playwright/test';
// Brings in the window fields the toaster reads.
import type {} from '../src/lib/toast';

/** The site's own toaster, mounted on every page whether or not it boots the runtime. */

// /servers/submit/ runs without the droid runtime, so its toasts never exist.
const PAGE = '/servers/submit/';

const raise = (
	page: Page,
	message: string,
	tone: 'success' | 'error' | 'info',
	duration?: number,
) =>
	page.evaluate(
		(detail) =>
			window.dispatchEvent(new CustomEvent('dsh-toast', { detail })),
		{ message, tone, duration },
	);

async function ready(page: Page) {
	await page.goto(PAGE);
	await page.waitForFunction(() => window.__dshToaster === true);
}

test.describe('Toasts', () => {
	test('a toast shows its message and dismisses itself', async ({ page }) => {
		await ready(page);
		await raise(page, 'Saved it.', 'success', 600);
		const toast = page.locator('.dsh-toast', { hasText: 'Saved it.' });
		await expect(toast).toBeVisible();
		await expect(toast).toHaveAttribute('data-tone', 'success');
		await expect(page.locator('.dsh-toasts')).toHaveAttribute(
			'aria-live',
			'polite',
		);
		await expect(toast).toHaveCount(0, { timeout: 3_000 });
	});

	test('the close button dismisses it', async ({ page }) => {
		await ready(page);
		await raise(page, 'Close me.', 'info');
		const toast = page.locator('.dsh-toast', { hasText: 'Close me.' });
		await toast.getByRole('button', { name: 'Dismiss' }).click();
		await expect(toast).toHaveCount(0);
	});

	test('an error is an alert; the others are not', async ({ page }) => {
		await ready(page);
		await raise(page, 'It broke.', 'error');
		await raise(page, 'Just so you know.', 'info');
		await expect(page.getByRole('alert')).toHaveText('It broke.');
		await expect(
			page.locator('.dsh-toast', { hasText: 'Just so you know.' }),
		).not.toHaveAttribute('role', /./);
	});

	test('a hovered toast waits', async ({ page }) => {
		await ready(page);
		await raise(page, 'Hold on.', 'info', 800);
		const toast = page.locator('.dsh-toast', { hasText: 'Hold on.' });
		await toast.hover();
		await page.waitForTimeout(1_500);
		await expect(toast).toBeVisible();
		await page.mouse.move(0, 0);
		await expect(toast).toHaveCount(0, { timeout: 3_000 });
	});

	test('no more than three at once, oldest first out', async ({ page }) => {
		await ready(page);
		for (const n of [1, 2, 3, 4]) await raise(page, `Toast ${n}`, 'info');
		await expect(page.locator('.dsh-toast:not(.dsh-toast-out)')).toHaveText(
			['Toast 2', 'Toast 3', 'Toast 4'],
		);
	});

	test('text is text, never markup', async ({ page }) => {
		await ready(page);
		await raise(page, '<b>bold</b><img src=x onerror=alert(1)>', 'info');
		const toast = page.locator('.dsh-toast').first();
		await expect(toast).toHaveText(
			'<b>bold</b><img src=x onerror=alert(1)>',
		);
		await expect(toast.locator('b, img')).toHaveCount(0);
	});

	test('toasts raised before the toaster mounts are shown', async ({
		page,
	}) => {
		await page.addInitScript(() => {
			window.__dshToastQueue = [
				{ message: 'Early one', tone: 'success' },
				{ message: 'Early two', tone: 'error' },
			];
		});
		await page.goto(PAGE);
		await expect(
			page.locator('.dsh-toast', { hasText: 'Early one' }),
		).toBeVisible();
		await expect(page.getByRole('alert')).toHaveText('Early two');
		expect(await page.evaluate(() => window.__dshToastQueue?.length)).toBe(
			0,
		);
	});
});
