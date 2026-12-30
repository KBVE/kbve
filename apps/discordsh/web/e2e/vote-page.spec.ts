import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** /v/<key>: one listing, one vote button. */

const ID = '900000000000000001';

const listing = (extra: Record<string, unknown> = {}) => ({
	listing_id: ID,
	kind: 'server',
	slug: 'anime-lounge',
	name: 'Anime Lounge',
	summary: 'Chill anime talk',
	icon_url: null,
	banner_url: null,
	categories: [1],
	tags: [],
	language: 'en',
	vote_count: 120,
	month_votes: 12,
	featured: false,
	verified: true,
	created_at: '2026-10-01T00:00:00+00:00',
	bumped_at: null,
	invite_code: 'anime',
	member_count: 5400,
	presence_count: 300,
	server_count: null,
	description: null,
	status: 1,
	updated_at: null,
	invite_dead: false,
	invite_permissions: null,
	prefix: null,
	support_invite: null,
	website_url: null,
	source_url: null,
	rating_avg: null,
	rating_count: 0,
	is_owner: false,
	is_staff: false,
	favorited: false,
	reminded: false,
	my_rating: null,
	my_vote_at: null,
	...extra,
});

async function stub(page: Page, row = listing()) {
	await page.route('https://js.hcaptcha.com/**', (route) =>
		route.fulfill({
			contentType: 'text/javascript',
			body: `window.hcaptcha = {
				render: () => 'w',
				execute: async () => ({ response: 'captcha-ok' }),
				reset() {},
				remove() {},
			};`,
		}),
	);
	await page.route(/\/api\/v1\/ballot\/listings\/[^/?]+$/, (route) =>
		route.fulfill({ json: row }),
	);
	const votes: unknown[] = [];
	await page.route('**/api/v1/ballot/vote', (route) => {
		votes.push(route.request().postDataJSON());
		return route.fulfill({ json: { success: true, vote_id: 'v1' } });
	});
	return votes;
}

test.describe('Vote page', () => {
	test('a vote counts once and the next waits in this browser', async ({
		page,
	}) => {
		await signIn(page);
		const votes = await stub(page);
		await page.goto(`/v/${ID}`);
		await expect(page).toHaveURL(/\/v\/anime-lounge$/);
		await expect(page).toHaveTitle('Vote for Anime Lounge | Discord.sh');
		const card = page.locator(`[data-vote-page="${ID}"]`);
		await expect(card.locator('[data-stat="total"] dd')).toHaveText('120');

		await card.getByRole('button', { name: 'Vote', exact: true }).click();
		await expect(card.locator('[data-stat="total"] dd')).toHaveText('121');
		await expect(card.locator('[data-stat="month"] dd')).toHaveText('13');
		await expect(
			card.getByRole('button', { name: 'Voted', exact: true }),
		).toBeDisabled();
		expect(votes).toEqual([
			{ listing_id: ID, captcha_token: 'captcha-ok' },
		]);

		// The server forgets nothing, but this copy of the row says no vote:
		// the browser's own lock still holds.
		await page.reload();
		await expect(
			card.getByRole('button', { name: 'Voted', exact: true }),
		).toBeDisabled();
		await expect(card).toContainText(/You can vote again in 1[12]h/);
		expect(votes).toHaveLength(1);
		await expect(
			card.getByRole('link', { name: 'View listing' }),
		).toHaveAttribute('href', '/s/anime-lounge/');
	});

	test('a signed-out vote asks for a sign-in, not a captcha', async ({
		page,
	}) => {
		const votes = await stub(page);
		await page.goto('/v/anime-lounge');
		await page.getByRole('button', { name: 'Vote', exact: true }).click();
		await expect(page.locator('.dsh-toast')).toHaveText('Sign in to vote.');
		expect(votes).toHaveLength(0);
	});

	test('the card the server wrote is the page: the island fills its slots', async ({
		page,
	}) => {
		const asked: string[] = [];
		page.on('request', (r) => {
			if (r.url().includes('/api/v1/ballot/listings/'))
				asked.push(r.url());
		});
		await stub(page);
		await page.route(`**/v/${ID}`, async (route) => {
			const response = await route.fetch();
			const seed = JSON.stringify({
				load: { state: 'ok', listing: listing() },
			}).replace(/</g, '\\u003c');
			const body = (await response.text()).replace(
				'data-vote-ssr></div>',
				`data-vote-ssr><script type="application/json" data-vote-json>${seed}</script>` +
					`<article class="dsv-card dsl-panel" data-vote-page="${ID}"><h1 class="dsv-name">Server copy</h1>` +
					'<dl class="dsv-stats"><div data-stat="month"><dt>This month</dt><dd>12</dd></div>' +
					'<div data-stat="total"><dt>All time</dt><dd>120</dd></div></dl>' +
					'<div data-slot="vote"><button type="button" class="dsl-btn">Stand-in</button></div>' +
					'<div class="dsv-links"><div data-slot="share"><button type="button" class="dsl-btn">Share stand-in</button></div></div></article></div>',
			);
			await route.fulfill({ response, body });
		});
		await page.goto(`/v/${ID}`);
		const card = page.locator(`[data-vote-page="${ID}"]`);
		await expect(
			card.getByRole('button', { name: 'Vote', exact: true }),
		).toBeVisible();
		await expect(
			card.getByRole('button', { name: 'Copy vote link' }),
		).toBeVisible();
		await expect(page.getByText(/Stand-in|Share stand-in/)).toHaveCount(0);
		await expect(card.getByRole('heading', { level: 1 })).toHaveText(
			'Server copy',
		);
		await expect(page.locator('[data-vote-page]')).toHaveCount(1);
		await expect(page).toHaveURL(/\/v\/anime-lounge$/);
		// A visitor is shown what the server wrote, not asked for again.
		expect(asked).toHaveLength(0);
	});

	test('a listing that is not live takes no votes', async ({ page }) => {
		await stub(page, listing({ status: 3 }));
		await page.goto('/v/anime-lounge');
		await expect(
			page.getByText('This listing is not taking votes.'),
		).toBeVisible();
		await expect(page.getByRole('button', { name: /Vote/ })).toHaveCount(0);
	});
});
