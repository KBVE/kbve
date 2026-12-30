import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** The directory read from /listings, and what it falls back to without it. */

const row = (n: number, extra: Record<string, unknown> = {}) => ({
	listing_id: `90000000000000000${n}`,
	kind: 'server',
	slug: `guild-${n}`,
	name: `Guild ${n}`,
	summary: `Summary ${n}`,
	icon_url: null,
	banner_url: null,
	categories: [1],
	tags: ['chill'],
	language: 'en',
	vote_count: 100 - n,
	month_votes: 10 - n,
	featured: false,
	verified: true,
	created_at: '2026-10-29T10:00:00+00:00',
	bumped_at: null,
	invite_code: `guild${n}`,
	member_count: 1200 * n,
	presence_count: 40 * n,
	server_count: null,
	...extra,
});

type Answer = {
	status?: number;
	listings?: unknown[];
	featured?: unknown[];
	tags?: { tag: string; uses: number }[];
};

async function ballot(page: Page, answer: Answer) {
	const asked: URL[] = [];
	await page.route('**/api/v1/ballot/listings?*', (route) => {
		const url = new URL(route.request().url());
		if (url.searchParams.get('featured')) {
			const featured = answer.featured ?? [];
			return route.fulfill({
				json: { listings: featured, total: featured.length },
			});
		}
		asked.push(url);
		if (answer.status)
			return route.fulfill({
				status: answer.status,
				json: { error: 'Not available yet' },
			});
		const listings = answer.listings ?? [];
		return route.fulfill({ json: { listings, total: listings.length } });
	});
	await page.route('**/api/v1/ballot/tags?*', (route) =>
		answer.status
			? route.fulfill({
					status: answer.status,
					json: { error: 'Not available yet' },
				})
			: route.fulfill({ json: { tags: answer.tags ?? [] } }),
	);
	return asked;
}

const last = (asked: URL[]) => asked[asked.length - 1]!;

test.describe('Directory from /listings', () => {
	test('a vote inside the cooldown says how long until the next', async ({
		page,
	}) => {
		await signIn(page);
		await ballot(page, { listings: [row(1)] });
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
		const at = new Date(Date.now() + (3 * 60 + 30) * 60_000);
		const hhmm = `${String(at.getUTCHours()).padStart(2, '0')}:${String(at.getUTCMinutes()).padStart(2, '0')}`;
		await page.route('**/api/v1/ballot/vote', (route) =>
			route.fulfill({
				status: 400,
				json: {
					success: false,
					vote_id: null,
					message: `Vote cooldown active. Try again after ${hhmm} UTC`,
				},
			}),
		);
		await page.goto('/');
		const card = page.locator('#directory .server-card').first();
		await card.getByRole('button', { name: 'Vote for Guild 1' }).click();
		const toast = page.locator('.dsh-toast');
		await expect(toast).toContainText(
			/You already voted for this\. You can vote again in 3h (29|30)m\./,
		);
		// A cooldown is a wait, not a failure.
		await expect(toast).toHaveAttribute('data-tone', 'info');
		await expect(card.getByRole('status')).toHaveCount(0);
	});

	test('a vote moves the count by one, and a second waits without asking', async ({
		page,
	}) => {
		await signIn(page);
		await ballot(page, { listings: [row(1)] });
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
		let votes = 0;
		await page.route('**/api/v1/ballot/vote', (route) => {
			votes++;
			return route.fulfill({ json: { success: true, vote_id: 'v1' } });
		});
		await page.goto('/');
		const card = page.locator('#directory .server-card').first();
		const button = card.getByRole('button', { name: 'Vote for Guild 1' });
		await expect(button).toHaveText('99');
		await button.click();
		await expect(button).toHaveText('100');
		expect(votes).toBe(1);

		// Another visit: this browser knows the vote would be refused.
		await page.reload();
		await page
			.locator('#directory .server-card')
			.first()
			.getByRole('button', { name: 'Vote for Guild 1' })
			.click();
		await expect(page.locator('.dsh-toast').last()).toContainText(
			/You can vote again in 1[12]h/,
		);
		expect(votes).toBe(1);
	});

	test('a signed-out vote asks for a sign-in, not a captcha', async ({
		page,
	}) => {
		await ballot(page, { listings: [row(1)] });
		let voted = false;
		await page.route('**/api/v1/ballot/vote', (route) => {
			voted = true;
			return route.fulfill({ status: 401, json: {} });
		});
		await page.goto('/');
		const card = page.locator('#directory .server-card').first();
		await card.getByRole('button', { name: 'Vote for Guild 1' }).click();
		await expect(page.locator('.dsh-toast')).toHaveText('Sign in to vote.');
		expect(voted).toBe(false);
	});

	// '/' also mounts droid's own toasts; /servers/ is a docs page.
	for (const path of ['/', '/servers/']) {
		test(`a vote on ${path} is answered by one toast`, async ({ page }) => {
			await ballot(page, { listings: [row(1)] });
			await page.goto(path);
			const card = page.locator('.server-card').first();
			await card
				.getByRole('button', { name: 'Vote for Guild 1' })
				.click();
			await expect(page.locator('.dsh-toast')).toHaveText(
				'Sign in to vote.',
			);
			await expect(page.locator('.dsh-toasts')).toHaveCount(1);
			await expect(page.getByText('Sign in to vote.')).toHaveCount(1);
		});
	}

	test('anywhere on a card opens its page, but join still joins', async ({
		page,
	}) => {
		await ballot(page, { listings: [row(1)] });
		await page.route('**/api/v1/ballot/listings/guild-1', (route) =>
			route.fulfill({
				status: 404,
				json: { error: 'Listing not found' },
			}),
		);
		await page.goto('/');
		const card = page.locator('#directory .server-card').first();
		await expect(card.locator('.dc-join')).toHaveAttribute(
			'href',
			'https://discord.gg/guild1',
		);
		// The name's link lies over the summary on purpose, so the click lands
		// on it rather than on the text Playwright would wait to be clear.
		await card.getByText('Summary 1').click({ force: true });
		await expect(page).toHaveURL(/\/s\/guild-1$/);
	});

	test('cards link to their pages and show who is online', async ({
		page,
	}) => {
		const asked = await ballot(page, {
			listings: [
				row(1, { featured: true }),
				row(2, { slug: null, language: null }),
			],
		});
		await page.goto('/');

		const cards = page.locator('#directory .server-card');
		await expect(cards).toHaveCount(2);
		await expect(cards.first().locator('.dsc-name-link')).toHaveAttribute(
			'href',
			'/s/guild-1',
		);
		await expect(cards.nth(1).locator('.dsc-name-link')).toHaveAttribute(
			'href',
			'/s/900000000000000002',
		);
		await expect(cards.first()).toContainText('40 online');
		await expect(cards.first()).toContainText('EN');
		await expect(cards.first()).toContainText('Featured');
		await expect(cards.nth(1)).not.toContainText('Featured');

		const q = last(asked).searchParams;
		expect(q.get('kind')).toBe('server');
		expect(q.get('sort')).toBe('votes');
		expect(q.has('nsfw')).toBe(false);
		expect(q.has('q')).toBe(false);
	});

	test('a search is debounced, sorted by relevance and kept in the link', async ({
		page,
	}) => {
		const asked = await ballot(page, { listings: [row(1)] });
		await page.goto('/');
		await expect(page.locator('.server-card')).toHaveCount(1);

		await page
			.getByRole('searchbox', { name: 'Search servers' })
			.fill('anim');
		await expect.poll(() => last(asked).searchParams.get('q')).toBe('anim');
		expect(asked.filter((u) => u.searchParams.has('q'))).toHaveLength(1);
		expect(last(asked).searchParams.get('sort')).toBe('relevance');
		await expect(page).toHaveURL(/[?&]q=anim/);
		await expect(page.getByRole('combobox', { name: 'Sort' })).toHaveValue(
			'relevance',
		);

		await page.getByRole('searchbox', { name: 'Search servers' }).fill('');
		await expect(page).not.toHaveURL(/q=/);
		await expect(page.getByRole('combobox', { name: 'Sort' })).toHaveValue(
			'votes',
		);
		await expect(
			page.getByRole('option', { name: 'Best Match' }),
		).toHaveCount(0);
	});

	test('a tag in the link filters until its chip is cleared', async ({
		page,
	}) => {
		const asked = await ballot(page, { listings: [row(1)] });
		await page.goto('/?tag=anime');
		await expect(page.locator('.server-card')).toHaveCount(1);
		expect(asked[0]!.searchParams.get('tag')).toBe('anime');

		await page.getByRole('button', { name: 'Clear tag anime' }).click();
		await expect(page).not.toHaveURL(/tag=/);
		await expect
			.poll(() => last(asked).searchParams.has('tag'))
			.toBe(false);
	});

	test('language and sort go into the request and the link', async ({
		page,
	}) => {
		const asked = await ballot(page, { listings: [row(1)] });
		await page.goto('/');
		await page
			.getByRole('combobox', { name: 'Language' })
			.selectOption('de');
		await expect
			.poll(() => last(asked).searchParams.get('language'))
			.toBe('de');
		await page
			.getByRole('combobox', { name: 'Sort' })
			.selectOption('online');
		await expect
			.poll(() => last(asked).searchParams.get('sort'))
			.toBe('online');
		await expect(page).toHaveURL(/lang=de/);
		await expect(page).toHaveURL(/sort=online/);
	});

	test('NSFW asks for an age once, then asks for nsfw', async ({ page }) => {
		const asked = await ballot(page, { listings: [row(1)] });
		await page.goto('/');
		await expect(page.locator('.server-card')).toHaveCount(1);

		await page.getByRole('button', { name: 'NSFW', exact: true }).click();
		const gate = page.getByRole('alertdialog', { name: 'Age check' });
		await expect(gate).toBeVisible();
		await gate.getByRole('button', { name: 'Cancel' }).click();
		await expect(gate).toBeHidden();
		expect(asked.some((u) => u.searchParams.has('nsfw'))).toBe(false);

		await page.getByRole('button', { name: 'NSFW', exact: true }).click();
		await page.getByRole('button', { name: 'I am 18 or older' }).click();
		await expect
			.poll(() => last(asked).searchParams.get('nsfw'))
			.toBe('true');
		expect(last(asked).searchParams.get('category')).toBe('12');

		await page.goto('/?category=nsfw');
		await expect(page.locator('.server-card')).toHaveCount(1);
		await expect(gate).toBeHidden();
		expect(last(asked).searchParams.get('nsfw')).toBe('true');
	});

	test('before the migration the old route answers, without search or pages', async ({
		page,
	}) => {
		await ballot(page, { status: 503 });
		const old: URL[] = [];
		await page.route('**/api/v1/ballot/servers?*', (route) => {
			old.push(new URL(route.request().url()));
			return route.fulfill({
				json: {
					servers: [
						{
							server_id: '900000000000000001',
							name: 'Old Guild',
							summary: 'Old',
							icon_url: null,
							banner_url: null,
							invite_code: 'old',
							categories: [1],
							tags: [],
							vote_count: 3,
							member_count: 10,
							is_online: true,
						},
					],
					total: 1,
				},
			});
		});
		await page.goto('/?tag=anime');

		const card = page.locator('#directory .server-card');
		await expect(card).toHaveCount(1);
		await expect(card).toContainText('Old Guild');
		await expect(card.locator('a[href^="/s/"]')).toHaveCount(0);
		await expect(page.getByRole('searchbox')).toHaveCount(0);
		await expect(
			page.getByRole('button', { name: /Clear tag/ }),
		).toHaveCount(0);
		await expect(page.locator('[data-featured]')).toBeHidden();
		await expect(page.locator('[data-tags]')).toBeHidden();
		expect(old[0]!.searchParams.has('tag')).toBe(false);
	});
});

test.describe('Front page', () => {
	test('the featured rail and tag strip show when there is something in them', async ({
		page,
	}) => {
		await ballot(page, {
			listings: [row(1)],
			featured: [row(3, { featured: true, name: 'Star Guild' })],
			tags: [
				{ tag: 'anime', uses: 4 },
				{ tag: 'rust', uses: 2 },
			],
		});
		await page.goto('/');

		const rail = page.locator('[data-featured]');
		await expect(rail).toBeVisible();
		await expect(rail.locator('.dsf-card')).toHaveCount(1);
		await expect(rail.locator('a')).toHaveAttribute('href', '/s/guild-3');
		await expect(rail).toContainText('Star Guild');

		const strip = page.locator('[data-tags]');
		await expect(
			strip.getByRole('link', { name: '#anime' }),
		).toHaveAttribute('href', '/?tag=anime#directory');
		// The grid leaves tags to the strip on this page.
		await expect(page.locator('.dsg-tags')).toHaveCount(0);
	});

	test('an empty rail stays hidden', async ({ page }) => {
		await ballot(page, { listings: [row(1)], featured: [], tags: [] });
		await page.goto('/');
		await expect(page.locator('.server-card')).toHaveCount(1);
		await expect(page.locator('[data-featured]')).toBeHidden();
		await expect(page.locator('[data-tags]')).toBeHidden();
	});
});

test.describe('Bots', () => {
	test('the bot directory asks for bots and counts their servers', async ({
		page,
	}) => {
		const asked = await ballot(page, {
			listings: [
				row(5, {
					kind: 'bot',
					slug: null,
					name: 'Helper Bot',
					invite_code: null,
					member_count: null,
					presence_count: null,
					server_count: 2500,
				}),
			],
			tags: [{ tag: 'moderation', uses: 3 }],
		});
		await page.goto('/bots/');

		const card = page.locator('#directory .server-card');
		await expect(card).toContainText('2.5K servers');
		await expect(card.locator('.dsc-name-link')).toHaveAttribute(
			'href',
			'/s/900000000000000005',
		);
		await expect(
			card.getByRole('link', { name: 'View Helper Bot' }),
		).toBeVisible();
		await expect(
			page.getByRole('link', { name: '+ List your bot' }),
		).toHaveAttribute('href', '/bots/submit/');
		expect(last(asked).searchParams.get('kind')).toBe('bot');

		await page.getByRole('button', { name: '#moderation' }).click();
		await expect
			.poll(() => last(asked).searchParams.get('tag'))
			.toBe('moderation');
		await expect(
			page.getByRole('option', { name: 'Most Online' }),
		).toHaveCount(0);
	});

	test('before the migration the bot directory is empty, not broken', async ({
		page,
	}) => {
		await ballot(page, { status: 503 });
		await page.goto('/bots/');
		await expect(page.locator('#directory')).toContainText(
			'No bots listed yet.',
		);
		await expect(page.getByText('cannot be reached')).toHaveCount(0);
	});
});

test.describe('A category page', () => {
	test('has its own heading and keeps the grid on its category', async ({
		page,
	}) => {
		const asked = await ballot(page, {
			listings: [row(1, { categories: [4] })],
		});
		await page.route('**/c/tech/', async (route) => {
			const response = await route.fetch();
			const body = (await response.text()).replace(
				'data-category-ssr></div>',
				'data-category-ssr><section><h2>Server copy</h2></section></div>',
			);
			await route.fulfill({ response, body });
		});
		await page.goto('/c/tech/');

		await expect(page).toHaveTitle(
			'Technology Discord servers | Discord.sh',
		);
		await expect(page.getByRole('heading', { level: 1 })).toHaveText(
			'Technology Discord servers',
		);
		await expect(
			page.locator('.dsc-name-link', { hasText: 'Guild 1' }),
		).toBeVisible();
		await expect(page.locator('[data-category-ssr]')).toHaveCount(0);
		expect(asked[0]!.searchParams.get('category')).toBe('4');
		await expect(page).toHaveURL(/\/c\/tech\/$/);

		await page.getByRole('button', { name: 'Gaming', exact: true }).click();
		await expect(page).toHaveURL(/\/c\/gaming\/$/);
		await expect(page.getByRole('heading', { level: 1 })).toHaveText(
			'Gaming Discord servers',
		);
	});

	test('every category is linked from the front page', async ({ page }) => {
		await ballot(page, {});
		await page.goto('/');
		const nav = page.getByRole('navigation', {
			name: 'browse by category',
		});
		await expect(nav.getByRole('link')).toHaveCount(11);
		await expect(
			nav.getByRole('link', { name: 'Technology Discord servers' }),
		).toHaveAttribute('href', '/c/tech/');
	});

	test('fits a phone', async ({ page }) => {
		await page.setViewportSize({ width: 360, height: 800 });
		await ballot(page, { listings: [row(1)] });
		await page.goto('/c/gaming/');
		await expect(
			page.locator('.dsc-name-link', { hasText: 'Guild 1' }),
		).toBeVisible();
		const [screen, wide] = await page.evaluate(() => [
			document.documentElement.clientWidth,
			document.body.scrollWidth,
		]);
		expect(wide).toBe(screen);
	});
});
