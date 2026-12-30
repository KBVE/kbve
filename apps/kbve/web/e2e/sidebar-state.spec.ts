import { test, expect, type Page } from '@playwright/test';

const ROOT = '[data-kbve-sidebar-root]';
const GROUPS_KEY = 'kbve:sidebar:groups';

const savedGroup = (page: Page, id: string) =>
	page.evaluate(
		([key, group]) => {
			const saved = JSON.parse(localStorage.getItem(key) ?? '{}');
			return saved[group] as boolean | undefined;
		},
		[GROUPS_KEY, id] as const,
	);

test('the rail collapses and stays collapsed across a reload', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	const root = page.locator(ROOT);
	const toggle = root.locator('[data-kbve-rail-toggle]');
	const expectCollapsed = async () => {
		await expect(root).toHaveAttribute('data-kbve-rail', 'collapsed');
		await expect(page.locator('html')).toHaveAttribute(
			'data-kbve-rail',
			'collapsed',
		);
		await expect(toggle).toHaveAttribute('aria-expanded', 'false');
	};
	await expect(root).toHaveAttribute('data-kbve-rail', 'expanded');

	await toggle.click();
	await expectCollapsed();
	await page.reload();
	await expectCollapsed();
});

test('a closed group stays closed across a reload, and opens when navigated into', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	const target = await page.evaluate((root) => {
		const groups = document.querySelectorAll<HTMLDetailsElement>(
			`${root} details[data-kbve-group][data-kbve-top]`,
		);
		for (const g of groups) {
			if (g.closest('[data-auth-visibility]')) continue;
			if (g.querySelector('[aria-current="page"]')) continue;
			const link = g.querySelector<HTMLAnchorElement>(
				':scope > [data-kbve-sublist] > li[data-kbve-item] > a[data-kbve-link]:not([data-auth-visibility])',
			);
			const href = link?.getAttribute('href') ?? '';
			if (!href.startsWith('/dashboard/')) continue;
			return {
				id: g.getAttribute('data-kbve-group-id') ?? '',
				open: g.open,
				href,
			};
		}
		return null;
	}, ROOT);
	test.skip(!target, 'no ungated top group without the current page');
	if (!target) return;

	const group = page.locator(
		`${ROOT} details[data-kbve-group-id="${target.id}"]`,
	);
	const summary = group.locator(':scope > summary > [data-kbve-label]');
	if (!target.open) await summary.click();
	await expect(group).toHaveJSProperty('open', true);
	await summary.click();
	await expect(group).toHaveJSProperty('open', false);
	await expect.poll(() => savedGroup(page, target.id)).toBe(false);

	await page.reload();
	await expect(group).toHaveJSProperty('open', false);

	await page.goto(target.href);
	await expect(
		group.locator(`a[data-kbve-link][href="${target.href}"]`),
	).toHaveAttribute('aria-current', 'page');
	await expect(group).toHaveJSProperty('open', true);
});

test('auth-gated sidebar items are hidden from an anonymous visitor', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	// Before the tone settles every gated item is hidden, so this would pass vacuously.
	await page
		.locator('html[data-auth-tone="anon"]')
		.waitFor({ state: 'attached', timeout: 60_000 });

	const gated = page.locator(
		`${ROOT} [data-auth-visibility="staff"], ${ROOT} [data-auth-visibility="auth"]`,
	);
	expect(await gated.count()).toBeGreaterThan(0);
	for (const item of await gated.all()) await expect(item).toBeHidden();
});

test('a filter that matches only gated links shows no group to an anonymous visitor', async ({
	page,
}) => {
	await page.goto('/dashboard/');
	await expect(page.locator(ROOT)).toBeVisible();
	await setTone(page, 'anon');

	const q = await page.evaluate((root) => {
		const label = (a: Element) =>
			(a.querySelector('[data-kbve-label]')?.textContent ?? '')
				.trim()
				.toLowerCase();
		const links = [...document.querySelectorAll(`${root} a[data-kbve-link]`)];
		const open = links
			.filter((a) => !a.closest('[data-auth-visibility]'))
			.map((a) => (a.textContent ?? '').trim().toLowerCase());
		for (const a of links) {
			if (!a.closest('[data-auth-visibility]')) continue;
			const q = label(a);
			if (q && !open.some((t) => t.includes(q))) return q;
		}
		return null;
	}, ROOT);
	test.skip(!q, 'no gated label that no open link shares');
	if (!q) return;

	await page.locator('[data-kbve-filter]').fill(q);
	await expect(
		page.locator(`${ROOT} details[data-kbve-group][data-kbve-top]`).filter({
			visible: true,
		}),
	).toHaveCount(0);
});

// Sets the tone itself, as ReactNav would once auth answers.
const setTone = (page: Page, tone: string | null) =>
	page.evaluate((t) => {
		const html = document.documentElement;
		if (t) html.setAttribute('data-auth-tone', t);
		else html.removeAttribute('data-auth-tone');
	}, tone);

const signedInGroup = async (page: Page) => {
	await page.goto('/dashboard/');
	await expect(page.locator(ROOT)).toBeVisible();
	return page.evaluate((root) => {
		const text = (a: Element) => (a.textContent ?? '').trim().toLowerCase();
		const links = [...document.querySelectorAll(`${root} a[data-kbve-link]`)];
		for (const wrap of document.querySelectorAll(
			`${root} li[data-auth-visibility="auth"]`,
		)) {
			const g = wrap.querySelector(':scope > details[data-kbve-top]');
			if (!g) continue;
			for (const a of wrap.querySelectorAll('a[data-kbve-link]')) {
				if (a.hasAttribute('data-auth-visibility')) continue;
				const q = (a.querySelector('[data-kbve-label]')?.textContent ?? '')
					.trim()
					.toLowerCase();
				if (q && !links.some((b) => !wrap.contains(b) && text(b).includes(q)))
					return { id: g.getAttribute('data-kbve-group-id') ?? '', q };
			}
		}
		return null;
	}, ROOT);
};

test('a signed-in group the filter hid comes back when a later query matches it', async ({
	page,
}) => {
	const pick = await signedInGroup(page);
	test.skip(!pick, 'no signed-in group with a label of its own');
	if (!pick) return;
	await setTone(page, 'auth');

	const filter = page.locator('[data-kbve-filter]');
	const group = page.locator(
		`${ROOT} details[data-kbve-group-id="${pick.id}"]`,
	);
	await filter.fill('zzzz');
	await expect(group).toBeHidden();
	await filter.fill(pick.q);
	await expect(group).toBeVisible();
});

test('a filter typed before auth answers is run again when it does', async ({
	page,
}) => {
	const pick = await signedInGroup(page);
	test.skip(!pick, 'no signed-in group with a label of its own');
	if (!pick) return;
	await setTone(page, null);

	const group = page.locator(
		`${ROOT} details[data-kbve-group-id="${pick.id}"]`,
	);
	await page.locator('[data-kbve-filter]').fill(pick.q);
	await expect(group).toBeHidden();
	await setTone(page, 'auth');
	await expect(group).toBeVisible();
});
