import { test, expect, type Page } from '@playwright/test';

const GROUPS_KEY = 'kbve:sidebar:groups';

const openGroups = (page: Page) =>
	page.$$eval('details[data-kbve-group][open]', (ds) =>
		ds.map((d) => d.getAttribute('data-kbve-group-id')),
	);

const savedGroups = (page: Page) =>
	page.evaluate((key) => localStorage.getItem(key), GROUPS_KEY);

// The toggle event is queued; let it land before reading storage.
const settle = (page: Page) => page.waitForTimeout(200);

const group = (page: Page, id: string) =>
	page.locator(`details[data-kbve-group-id="${id}"]`);

// Closes, as a visitor would, an ungated group that does not hold the current page.
const closeOne = async (page: Page) => {
	await page.goto('/dashboard/');
	const target = await page.evaluate(() => {
		for (const g of document.querySelectorAll<HTMLDetailsElement>(
			'details[data-kbve-group][data-kbve-top][open]',
		)) {
			if (g.closest('[data-auth-visibility]')) continue;
			if (g.querySelector('[aria-current="page"]')) continue;
			const link = g.querySelector<HTMLAnchorElement>(
				'a[data-kbve-link][href^="/dashboard/"]:not([data-auth-visibility])',
			);
			if (!link) continue;
			return {
				id: g.getAttribute('data-kbve-group-id') ?? '',
				href: link.getAttribute('href') ?? '',
				label: (
					link.querySelector('[data-kbve-label]')?.textContent ?? ''
				).trim(),
			};
		}
		return null;
	});
	if (!target) throw new Error('no group to close');
	await group(page, target.id)
		.locator(':scope > summary > [data-kbve-label]')
		.click();
	await expect(group(page, target.id)).toHaveJSProperty('open', false);
	await expect
		.poll(() => savedGroups(page))
		.toBe(JSON.stringify({ [target.id]: false }));
	return target;
};

test('a first visit saves no group', async ({ page }) => {
	await page.goto('/dashboard/');
	await expect(page.locator('[data-kbve-sidebar-root]')).toBeVisible();
	await settle(page);
	expect(await savedGroups(page)).toBeNull();
});

test('a group closed, navigated into and out of, is closed again', async ({
	page,
}) => {
	const target = await closeOne(page);
	const saved = await savedGroups(page);

	await page.goto(target.href);
	await expect(group(page, target.id)).toHaveJSProperty('open', true);
	await settle(page);
	expect(await savedGroups(page)).toBe(saved);

	await page.goto('/dashboard/');
	await expect(group(page, target.id)).toHaveJSProperty('open', false);
	await settle(page);
	expect(await savedGroups(page)).toBe(saved);
});

test('a filter opens groups without saving them, and Esc restores the open set', async ({
	page,
}) => {
	const target = await closeOne(page);
	const before = await openGroups(page);
	const saved = await savedGroups(page);

	const filter = page.locator('[data-kbve-filter]');
	await filter.fill(target.label);
	await expect(group(page, target.id)).toHaveAttribute('open', '');
	await settle(page);
	expect(await savedGroups(page)).toBe(saved);

	await filter.press('Escape');
	await settle(page);
	expect(await openGroups(page)).toEqual(before);
	expect(await savedGroups(page)).toBe(saved);
});
