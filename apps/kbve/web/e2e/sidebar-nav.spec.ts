import { test, expect } from '@playwright/test';

const ROOT = '[data-kbve-sidebar-root]';

test('the top-level groups and their links render', async ({ page }) => {
	await page.goto('/dashboard/');
	const root = page.locator(ROOT);
	await expect(root).toBeVisible();

	const tops = root.locator('details[data-kbve-group][data-kbve-top]');
	expect(await tops.count()).toBeGreaterThan(0);
	for (const group of await tops.all()) {
		await expect(group).toHaveAttribute('data-kbve-group-id', /.+/);
		await expect(
			group.locator(':scope > [data-kbve-summary] [data-kbve-label]'),
		).not.toBeEmpty();
		expect(await group.locator('a[data-kbve-link]').count()).toBeGreaterThan(
			0,
		);
	}
});

test('the filter narrows links, hides empty groups, and Esc clears it', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	await expect(page.locator(ROOT)).toBeVisible();

	const pick = await page.evaluate((rootSel) => {
		const root = document.querySelector(rootSel);
		if (!root) return null;
		const text = (el: Element | null | undefined) =>
			(el?.textContent ?? '').trim().toLowerCase();
		const ungated = (el: Element) => !el.closest('[data-auth-visibility]');
		const tops = [
			...root.querySelectorAll('details[data-kbve-group][data-kbve-top]'),
		].filter(ungated);
		const links = [...root.querySelectorAll('a[data-kbve-link]')].filter(
			ungated,
		);
		for (const link of links) {
			const q = text(link.querySelector('[data-kbve-label]'));
			if (!q) continue;
			const empty = tops.find(
				(g) =>
					![...g.querySelectorAll('a[data-kbve-link]')].some((a) =>
						text(a).includes(q),
					),
			);
			if (empty)
				return {
					q,
					href: link.getAttribute('href') ?? '',
					empty: empty.getAttribute('data-kbve-group-id') ?? '',
				};
		}
		return null;
	}, ROOT);
	test.skip(!pick, 'no label that leaves a group empty');
	if (!pick) return;

	const filter = page.locator('[data-kbve-filter]');
	await filter.fill(pick.q);

	await expect(
		page.locator(`${ROOT} a[data-kbve-link][href="${pick.href}"]`).first(),
	).toBeVisible();
	const empty = page.locator(
		`${ROOT} details[data-kbve-group-id="${pick.empty}"]`,
	);
	await expect(empty).toBeHidden();
	await expect(empty.locator('xpath=..')).toHaveAttribute(
		'data-kbve-filtered',
		'',
	);

	const shown = await page.$$eval(`${ROOT} a[data-kbve-link]`, (links) =>
		links
			.filter((a) => !a.closest('[data-kbve-filtered]'))
			.map((a) => (a.textContent ?? '').trim().toLowerCase()),
	);
	expect(shown.length).toBeGreaterThan(0);
	for (const label of shown) expect(label).toContain(pick.q);

	await filter.press('Escape');
	await expect(filter).toHaveValue('');
	await expect(page.locator(`${ROOT} [data-kbve-filtered]`)).toHaveCount(0);
	await expect(empty).toBeVisible();
});

test('a nested page is marked current and its ancestor groups are open', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	await expect(page.locator(ROOT)).toBeVisible();

	const href = await page.evaluate((rootSel) => {
		const root = document.querySelector(rootSel);
		if (!root) return null;
		const depth = (a: Element) => {
			let n = 0;
			for (let p = a.parentElement; p && p !== root; p = p.parentElement)
				if (p.tagName === 'DETAILS') n++;
			return n;
		};
		const here = window.location.pathname;
		const links = [
			...root.querySelectorAll('a[data-kbve-link][href^="/"]'),
		].filter(
			(a) =>
				!a.closest('[data-auth-visibility]') &&
				a.getAttribute('aria-current') !== 'page' &&
				a.getAttribute('href') !== here &&
				depth(a) > 0,
		);
		links.sort((a, b) => depth(b) - depth(a));
		return links[0]?.getAttribute('href') ?? null;
	}, ROOT);
	test.skip(!href, 'no nested internal link');
	if (!href) return;

	await page.goto(href);
	const link = page
		.locator(`${ROOT} a[data-kbve-link][href="${href}"]`)
		.first();
	await expect(link).toHaveAttribute('aria-current', 'page');
	await expect(link).toBeVisible();

	const closed = await link.evaluate((a) => {
		const shut: string[] = [];
		for (
			let p = a.parentElement;
			p && !p.hasAttribute('data-kbve-sidebar-root');
			p = p.parentElement
		)
			if (p instanceof HTMLDetailsElement && !p.open)
				shut.push(p.getAttribute('data-kbve-group-id') ?? '');
		return shut;
	});
	expect(closed).toEqual([]);
});
