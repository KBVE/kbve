import { test, expect, type Page } from '@playwright/test';

/**
 * The front page and the directory read one ballot endpoint; these pin what
 * each answer from it looks like, with ballot stubbed.
 */

const server = (n: number, extra: Record<string, unknown> = {}) => ({
	server_id: `90000000000000000${n}`,
	name: `Guild ${n}`,
	summary: `Summary ${n}`,
	icon_url: null,
	banner_url: null,
	invite_code: `guild${n}`,
	categories: [1, 4],
	tags: [],
	vote_count: 100 - n,
	member_count: 1200 * n,
	is_online: true,
	...extra,
});

async function directory(
	page: Page,
	answer: { status?: number; servers?: unknown[]; total?: number },
) {
	const asked: URL[] = [];
	await page.route('**/api/v1/ballot/servers?*', (route) => {
		asked.push(new URL(route.request().url()));
		if (answer.status && answer.status !== 200) {
			return route.fulfill({ status: answer.status, body: '{}' });
		}
		return route.fulfill({
			json: { servers: answer.servers ?? [], total: answer.total ?? 0 },
		});
	});
	return asked;
}

test.describe('Front page', () => {
	test('the board ranks the top servers and counts the directory', async ({
		page,
	}) => {
		await directory(page, {
			servers: [1, 2, 3].map((n) => server(n)),
			total: 3,
		});
		await page.goto('/');

		const rows = page.locator('[data-board] .board-row');
		await expect(rows).toHaveCount(3);
		await expect(rows.first()).toContainText('Guild 1');
		await expect(rows.first()).toContainText('Gaming');
		await expect(rows.first().locator('a')).toHaveAttribute(
			'href',
			'/s/900000000000000001',
		);
		await expect(page.locator('[data-board-count]')).toHaveText(
			'3 servers listed',
		);
		await expect(page.locator('[data-board-sub]')).toHaveText('by votes');

		const cards = page.locator('#directory .server-card');
		await expect(cards).toHaveCount(3);
		await expect(cards.first()).toContainText('Technology');
	});

	test('with monthly counts the board says so', async ({ page }) => {
		await directory(page, {
			servers: [server(1, { month_votes: 4, slug: 'guild-1' })],
			total: 1,
		});
		await page.goto('/');
		await expect(page.locator('[data-board-sub]')).toHaveText(
			'votes this month',
		);
		await expect(page.locator('.board-votes').first()).toHaveText('4');
	});

	test('an empty directory invites the first listing, never samples', async ({
		page,
	}) => {
		await directory(page, { servers: [], total: 0 });
		await page.goto('/');
		await expect(page.locator('[data-board-note]')).toContainText(
			'Nothing listed yet',
		);
		await expect(page.locator('#directory')).toContainText(
			'No servers listed yet.',
		);
		await expect(page.locator('.server-card')).toHaveCount(0);
		await expect(page.locator('[data-board-count]')).toBeHidden();
	});

	test('a failing directory says so and can be retried', async ({ page }) => {
		const asked = await directory(page, { status: 502 });
		await page.goto('/');
		await expect(page.locator('[data-board-note]')).toContainText(
			'cannot be reached',
		);
		const retry = page.getByRole('button', { name: 'Try again' });
		await expect(retry).toBeVisible();
		await expect(page.locator('.server-card')).toHaveCount(0);

		const before = asked.length;
		await retry.click();
		await expect.poll(() => asked.length).toBeGreaterThan(before);
	});

	test('a category in the link filters the directory', async ({ page }) => {
		const asked = await directory(page, {
			servers: [server(1)],
			total: 1,
		});
		await page.goto('/?category=tech');
		await expect(page.locator('.server-card')).toHaveCount(1);
		expect(asked.some((u) => u.searchParams.get('category') === '4')).toBe(
			true,
		);

		await page.getByRole('button', { name: 'All', exact: true }).click();
		await expect(page).toHaveURL(/\/$/);
	});
});

test.describe('Footer', () => {
	for (const path of ['/servers/submit/', '/guides/getting-started/']) {
		test(`on ${path} it says what the site is not, and links kbve.com policies`, async ({
			page,
		}) => {
			await page.goto(path);
			const footer = page.locator('.site-footer');
			const notice = footer.locator('[data-footer-notice]');
			await expect(notice).toContainText(
				'Discord.sh is not affiliated with, endorsed by or sponsored by Discord Inc.',
			);
			await expect(notice).toContainText(
				'This site uses affiliate links.',
			);
			for (const [name, href] of [
				['Terms of Service', 'https://kbve.com/legal/tos/'],
				['Privacy Policy', 'https://kbve.com/legal/privacy/'],
				['EULA', 'https://kbve.com/legal/eula/'],
				['Disclaimer', 'https://kbve.com/legal/disclaimer/'],
				['All policies', 'https://kbve.com/legal/'],
			]) {
				await expect(
					footer.getByRole('link', { name, exact: true }),
				).toHaveAttribute('href', href);
			}
		});
	}
});

test.describe('Search data', () => {
	const data = async (page: Page, path: string) => {
		await page.goto(path);
		const text = await page
			.locator('script[type="application/ld+json"]')
			.textContent();
		return JSON.parse(text ?? 'null');
	};

	test('the home page names the site', async ({ page }) => {
		const [site, organization] = await data(page, '/');
		expect(site).toMatchObject({ '@type': 'WebSite', name: 'Discord.sh' });
		expect(organization['@type']).toBe('Organization');
		await expect(page.locator('meta[name="description"]')).toHaveAttribute(
			'content',
			/ranked by member votes/,
		);
	});

	test('the bots page is a collection', async ({ page }) => {
		expect((await data(page, '/bots/'))['@type']).toBe('CollectionPage');
	});
});
