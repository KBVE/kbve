import { test, expect, type Page, type Request } from '@playwright/test';
import { signIn } from './session';

/** /s/<key>: one listing, with ballot stubbed. */

const ID = '900000000000000001';
const BOT = '900000000000000002';

const listing = (extra: Record<string, unknown> = {}) => ({
	listing_id: ID,
	kind: 'server',
	slug: 'anime-lounge',
	name: 'Anime Lounge',
	summary: 'Watch along every Friday.',
	description: 'Line one\n<b>not bold</b>\nLine three',
	icon_url: 'https://cdn.example/icon.png',
	banner_url: null,
	categories: [2, 7],
	tags: ['anime', 'watch-party'],
	language: 'ja',
	status: 1,
	vote_count: 120,
	month_votes: 12,
	featured: true,
	verified: true,
	created_at: '2026-10-01T10:00:00+00:00',
	updated_at: null,
	bumped_at: null,
	invite_code: 'anime',
	member_count: 5400,
	presence_count: 321,
	invite_dead: false,
	invite_permissions: null,
	prefix: null,
	support_invite: null,
	website_url: null,
	source_url: null,
	server_count: null,
	rating_avg: 4.5,
	rating_count: 2,
	is_owner: false,
	is_staff: false,
	favorited: false,
	reminded: false,
	my_rating: null,
	my_vote_at: null,
	...extra,
});

const review = (n: number, extra: Record<string, unknown> = {}) => ({
	review_id: `r${n}`,
	username: `user${n}`,
	rating: 5,
	body: `Great ${n}`,
	reply: null,
	created_at: '2026-10-20T10:00:00+00:00',
	updated_at: null,
	reply_at: null,
	...extra,
});

type Sent = {
	method: string;
	path: string;
	query: string;
	body: unknown;
	auth: string | null;
};

async function stub(
	page: Page,
	opts: {
		get?: { status?: number; json?: unknown };
		reviews?: unknown[];
		total?: number;
		related?: { status?: number; json?: unknown };
		act?: (s: Sent) => { status?: number; json: unknown } | undefined;
	} = {},
) {
	const sent: Sent[] = [];
	const record = (r: Request): Sent => ({
		method: r.method(),
		path: new URL(r.url()).pathname,
		query: new URL(r.url()).search,
		body: r.postData() ? r.postDataJSON() : null,
		auth: r.headers()['authorization'] ?? null,
	});
	await page.route('https://js.hcaptcha.com/**', (route) =>
		route.fulfill({
			contentType: 'text/javascript',
			body: `window.hcaptcha = {
				render: () => 'w1',
				execute: async () => ({ response: 'captcha-ok' }),
				reset() {},
				remove() {},
			};`,
		}),
	);
	await page.route(
		/\/api\/v1\/ballot\/(listings|reviews|vote)(\/|$|\?)/,
		(route) => {
			const s = record(route.request());
			sent.push(s);
			if (
				s.method === 'GET' &&
				/^\/api\/v1\/ballot\/listings\/[^/]+$/.test(s.path)
			) {
				return route.fulfill({
					status: opts.get?.status ?? 200,
					json: opts.get?.json ?? listing(),
				});
			}
			if (s.method === 'GET' && s.path === '/api/v1/ballot/listings') {
				return route.fulfill({
					status: opts.related?.status ?? 200,
					json: opts.related?.json ?? { listings: [], total: 0 },
				});
			}
			if (s.method === 'GET' && s.path.endsWith('/reviews')) {
				const reviews = opts.reviews ?? [];
				return route.fulfill({
					json: { reviews, total: opts.total ?? reviews.length },
				});
			}
			if (s.path.endsWith('/events'))
				return route.fulfill({ status: 204 });
			const answer = opts.act?.(s) ?? {
				json: { success: true, message: 'Done.' },
			};
			return route.fulfill({
				status: answer.status ?? 200,
				json: answer.json,
			});
		},
	);
	return sent;
}

const posts = (sent: Sent[], suffix: string) =>
	sent.filter((s) => s.method !== 'GET' && s.path.endsWith(suffix));

test.describe('A listing page', () => {
	test('shows the listing, counts one view, and moves to its slug', async ({
		page,
	}) => {
		const sent = await stub(page, { reviews: [review(1)] });
		const response = await page.goto(`/s/${ID}`);
		expect(response!.status()).toBe(200);

		const article = page.locator(`[data-listing="${ID}"]`);
		await expect(article.getByRole('heading', { level: 1 })).toHaveText(
			'Anime Lounge',
		);
		await expect(page).toHaveURL(/\/s\/anime-lounge$/);
		await expect(page).toHaveTitle('Anime Lounge | Discord.sh');
		await expect(article).toContainText('Verified');
		await expect(article).toContainText('Featured');
		await expect(article).toContainText('日本語');
		await expect(article).toContainText('5,400');
		await expect(article).toContainText('321');
		await expect(article).toContainText(/votes this month/i);
		await expect(article).toContainText('4.5 from 2 reviews');

		const about = article.locator('.dsl-text').first();
		expect(await about.innerText()).toBe(
			'Line one\n<b>not bold</b>\nLine three',
		);
		await expect(about.locator('b')).toHaveCount(0);

		await expect(
			article
				.getByRole('complementary')
				.getByRole('link', { name: 'Anime & Manga' }),
		).toHaveAttribute('href', '/c/anime/');
		await expect(
			article.getByRole('link', { name: '#watch-party' }),
		).toHaveAttribute('href', '/?tag=watch-party#directory');
		await expect(article.locator('[data-review="r1"]')).toContainText(
			'Great 1',
		);
		await expect(
			article.getByRole('link', { name: 'Edit in dashboard' }),
		).toHaveCount(0);

		await expect.poll(() => posts(sent, '/events').length).toBe(1);
		expect(posts(sent, '/events')[0]!.body).toEqual({ event: 'view' });
	});

	test('join counts a join and opens the invite', async ({
		page,
		context,
	}) => {
		const sent = await stub(page);
		await context.route('https://discord.gg/**', (route) =>
			route.fulfill({ body: 'discord' }),
		);
		await page.goto('/s/anime-lounge');
		const join = page.getByRole('link', { name: 'Join' });
		await expect(join).toHaveAttribute('href', 'https://discord.gg/anime');
		const popup = page.waitForEvent('popup');
		await join.click();
		await popup;
		await expect
			.poll(() =>
				posts(sent, '/events').map(
					(s) => (s.body as { event: string }).event,
				),
			)
			.toEqual(['view', 'join']);
	});

	test('a key nobody has is a friendly not-found', async ({ page }) => {
		await stub(page, {
			get: { status: 404, json: { error: 'Listing not found' } },
		});
		await page.goto('/s/nobody-here');
		await expect(
			page.getByRole('heading', { name: 'Nothing listed here' }),
		).toBeVisible();
		await expect(
			page.getByRole('link', { name: 'Back to the directory' }),
		).toHaveAttribute('href', '/#directory');
	});

	test('before the migration it says it cannot be shown', async ({
		page,
	}) => {
		await stub(page, {
			get: { status: 503, json: { error: 'Not available yet' } },
		});
		await page.goto('/s/anime-lounge/');
		await expect(
			page.getByRole('heading', {
				name: 'This listing cannot be shown right now',
			}),
		).toBeVisible();
		await expect(
			page.getByRole('button', { name: 'Try again' }),
		).toBeVisible();
	});

	test('a key that cannot be a listing is the 404 page', async ({ page }) => {
		const response = await page.goto('/s/Not_A_Key');
		expect(response!.status()).toBe(404);
	});

	test('a bot offers its invite and only its https links', async ({
		page,
	}) => {
		await stub(page, {
			get: {
				json: listing({
					listing_id: BOT,
					kind: 'bot',
					slug: null,
					invite_code: null,
					member_count: null,
					presence_count: null,
					server_count: 1234,
					invite_permissions: 274877975552,
					website_url: 'https://helper.example/',
					source_url: 'http://insecure.example/',
					support_invite: 'helpdesk',
					prefix: '!',
				}),
			},
		});
		await page.goto(`/s/${BOT}`);
		await expect(
			page.getByRole('link', { name: 'Invite' }),
		).toHaveAttribute(
			'href',
			`https://discord.com/oauth2/authorize?client_id=${BOT}&scope=bot%20applications.commands&permissions=274877975552`,
		);
		await expect(page.getByText('1,234')).toBeVisible();
		const website = page.getByRole('link', { name: 'Website' });
		await expect(website).toHaveAttribute(
			'href',
			'https://helper.example/',
		);
		await expect(website).toHaveAttribute('rel', 'noopener nofollow ugc');
		await expect(
			page.getByRole('link', { name: 'Source code' }),
		).toHaveCount(0);
		await expect(
			page.getByRole('link', { name: 'Support server' }),
		).toHaveAttribute('href', 'https://discord.gg/helpdesk');
	});

	test('the vote badge snippet names the badge and the page', async ({
		page,
	}) => {
		await stub(page, { get: { json: listing({ is_owner: true }) } });
		await page.goto('/s/anime-lounge');
		await page.getByText('Add a vote badge').click();
		await expect(
			page.getByRole('textbox', { name: 'Markdown embed' }),
		).toHaveValue(
			`[![Vote on discord.sh](https://discord.sh/api/v1/ballot/listings/${ID}/badge.svg)](https://discord.sh/v/anime-lounge)`,
		);
	});

	test('a visitor is offered no vote badge', async ({ page }) => {
		await stub(page);
		await page.goto('/s/anime-lounge');
		await expect(page.locator(`[data-listing="${ID}"]`)).toBeVisible();
		await expect(page.getByText('Add a vote badge')).toHaveCount(0);
	});

	test('the breadcrumb leads back to the directory and its category', async ({
		page,
	}) => {
		await stub(page);
		await page.goto('/s/anime-lounge');
		const crumbs = page.getByRole('navigation', { name: 'Breadcrumb' });
		await expect(
			crumbs.getByRole('link', { name: 'Servers' }),
		).toHaveAttribute('href', '/');
		await expect(
			crumbs.getByRole('link', { name: 'Anime & Manga' }),
		).toHaveAttribute('href', '/c/anime/');
	});

	test('a recent vote waits out its cooldown', async ({ page }) => {
		await stub(page, {
			get: {
				json: listing({
					my_vote_at: new Date(
						Date.now() - 2 * 3600_000,
					).toISOString(),
				}),
			},
		});
		await page.goto('/s/anime-lounge');
		await expect(
			page.getByText(/You can vote again in (9h 5\dm|10h 0m)/),
		).toBeVisible();
		await expect(
			page.getByRole('button', { name: /^Vote/ }),
		).toBeDisabled();
	});

	test('a vote older than the cooldown can be cast again', async ({
		page,
	}) => {
		await stub(page, {
			get: {
				json: listing({
					my_vote_at: new Date(
						Date.now() - 13 * 3600_000,
					).toISOString(),
				}),
			},
		});
		await page.goto('/s/anime-lounge');
		await expect(page.getByRole('button', { name: /^Vote/ })).toBeEnabled();
		await expect(page.getByText(/You can vote again/)).toHaveCount(0);
	});

	test('more like this shows others in its category, never itself', async ({
		page,
	}) => {
		const row = (id: string, name: string) => ({
			...listing({ listing_id: id, slug: null, name }),
			description: undefined,
		});
		const sent = await stub(page, {
			related: {
				json: {
					listings: [
						row(ID, 'Anime Lounge'),
						row('900000000000000011', 'Manga Corner'),
						row('900000000000000012', 'Studio Nights'),
					],
					total: 3,
				},
			},
		});
		await page.goto('/s/anime-lounge');
		const more = page.getByRole('region', { name: 'More like this' });
		await expect(more.locator('.dc-card')).toHaveCount(2);
		await expect(more).toContainText('Manga Corner');
		await expect(more).toContainText('Studio Nights');
		await expect(more).not.toContainText('Anime Lounge');
		await expect(
			more.getByRole('link', { name: 'Manga Corner', exact: true }),
		).toHaveAttribute('href', '/s/900000000000000011');
		const asked = sent.find(
			(s) => s.method === 'GET' && s.path === '/api/v1/ballot/listings',
		);
		expect(asked?.query).toBe('?kind=server&category=2&limit=5&sort=votes');
	});

	test('more like this is gone when ballot cannot answer', async ({
		page,
	}) => {
		const sent = await stub(page, {
			related: { status: 503, json: { error: 'Not available yet' } },
		});
		await page.goto('/s/anime-lounge');
		await expect(page.locator(`[data-listing="${ID}"]`)).toBeVisible();
		await expect
			.poll(() =>
				sent.some(
					(s) =>
						s.method === 'GET' &&
						s.path === '/api/v1/ballot/listings',
				),
			)
			.toBe(true);
		await expect(page.getByText('More like this')).toHaveCount(0);
	});

	test('share copies the link', async ({ page, context }) => {
		await context.grantPermissions(['clipboard-read', 'clipboard-write']);
		await stub(page);
		await page.goto('/s/anime-lounge');
		await page.getByRole('button', { name: 'Share' }).click();
		await expect(page.locator('.dsh-toast')).toHaveText('Link copied.');
		expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
			'https://discord.sh/s/anime-lounge',
		);
	});
});

test.describe('A listing page, signed in', () => {
	test('votes, bumps, favorites and reminders reach ballot with the session', async ({
		page,
	}) => {
		await signIn(page);
		const sent = await stub(page, {
			act: (s) =>
				s.path.endsWith('/vote')
					? { json: { success: true, vote_id: 'v1' } }
					: s.path.endsWith('/bump')
						? {
								status: 400,
								json: {
									success: false,
									message:
										'Bumped recently. Bump again after 14:00 UTC',
								},
							}
						: undefined,
		});
		await page.goto('/s/anime-lounge');
		const article = page.locator(`[data-listing="${ID}"]`);
		await expect(article).toBeVisible();
		const get = sent.find(
			(s) => s.method === 'GET' && s.path.endsWith('/anime-lounge'),
		);
		expect(get?.auth).toMatch(/^Bearer /);

		await page.getByRole('button', { name: 'Vote' }).click();
		await expect(
			page.locator('.dsh-toast-success', {
				hasText: 'Vote counted for Anime Lounge. Thank you!',
			}),
		).toBeVisible();
		expect(posts(sent, '/vote')[0]!.body).toEqual({
			listing_id: ID,
			captcha_token: 'captcha-ok',
		});
		await expect(article.locator('[data-stat="month"]')).toContainText(
			'13',
		);
		await expect(
			page.getByRole('button', { name: /^Vote/ }),
		).toBeDisabled();
		await expect(article).toContainText(/You can vote again in 1[12]h/);

		await page.getByRole('button', { name: 'Bump' }).click();
		await expect(
			page.locator('.dsh-toast', { hasText: /Bumped recently/ }),
		).toHaveAttribute('data-tone', 'info');
		expect(posts(sent, '/bump')[0]!.body).toEqual({
			captcha_token: 'captcha-ok',
		});

		await page.getByRole('button', { name: 'Favorite' }).click();
		await expect(
			page.getByRole('button', { name: 'Favorited' }),
		).toHaveAttribute('aria-pressed', 'true');
		await expect(
			page.locator('.dsh-toast', {
				hasText: 'Added Anime Lounge to your favorites.',
			}),
		).toBeVisible();
		expect(posts(sent, '/favorite')[0]).toMatchObject({
			method: 'PUT',
			body: { on: true },
		});

		await page.getByRole('button', { name: 'Remind me' }).click();
		await expect(
			page.getByRole('button', { name: 'Reminder on' }),
		).toBeVisible();
		await page.getByRole('button', { name: 'Reminder on' }).click();
		await expect(
			page.getByRole('button', { name: 'Remind me' }),
		).toBeVisible();
		expect(posts(sent, '/reminder').map((s) => s.body)).toEqual([
			{ on: true },
			{ on: false },
		]);
	});

	test('a report carries its reason, detail and captcha', async ({
		page,
	}) => {
		await signIn(page);
		const sent = await stub(page);
		await page.goto('/s/anime-lounge');
		await page.getByRole('button', { name: 'Report' }).click();
		const dialog = page.getByRole('dialog', {
			name: 'Report this listing',
		});
		await dialog.getByLabel('Scam or phishing').check();
		await dialog.getByLabel('Details (optional)').fill('Fake nitro links');
		await dialog.getByRole('button', { name: 'Send report' }).click();
		await expect(page.locator('.dsh-toast-success')).toHaveText(
			'Report sent. Staff will take a look.',
		);
		await expect(dialog).toHaveCount(0);
		expect(posts(sent, '/report')[0]!.body).toEqual({
			reason: 4,
			detail: 'Fake nitro links',
			captcha_token: 'captcha-ok',
		});
	});

	test('a review before a vote is explained', async ({ page }) => {
		await signIn(page);
		const sent = await stub(page, {
			act: (s) =>
				s.path.endsWith('/review')
					? {
							status: 400,
							json: {
								success: false,
								review_id: null,
								message:
									'Vote for this listing before reviewing it.',
							},
						}
					: undefined,
		});
		await page.goto('/s/anime-lounge');
		await page
			.getByRole('radio', { name: '4 stars' })
			.check({ force: true });
		await page.getByRole('textbox', { name: 'Review' }).fill('Nice place');
		await page.getByRole('button', { name: 'Save review' }).click();
		await expect(
			page.locator('.dsh-toast', {
				hasText: 'Only people who have voted can review',
			}),
		).toBeVisible();
		expect(posts(sent, '/review')[0]).toMatchObject({
			method: 'PUT',
			body: { rating: 4, body: 'Nice place' },
		});
	});

	test('an owner verifies a live listing for the badge from its page', async ({
		page,
	}) => {
		await signIn(page);
		await stub(page, {
			get: { json: listing({ is_owner: true, verified: false }) },
		});
		let verified = 0;
		await page.route(`**/api/v1/ballot/servers/${ID}/verify`, (route) => {
			verified += 1;
			return verified === 1
				? route.fulfill({
						status: 409,
						json: {
							success: false,
							error: 'Add the discord.sh bot to your server, then verify again.',
							bot_invite_url:
								'https://discord.com/oauth2/authorize?client_id=1',
						},
					})
				: route.fulfill({
						json: {
							success: true,
							server_id: ID,
							message: 'Server verified.',
						},
					});
		});
		await page.goto('/s/anime-lounge');
		const article = page.locator('article');
		await expect(article).toContainText('for the Verified badge');
		await expect(page.getByRole('button', { name: 'Vote' })).toBeVisible();
		// An owner never reports their own listing.
		await expect(page.getByRole('button', { name: /Report/ })).toHaveCount(
			0,
		);

		await page.getByRole('button', { name: 'Verify ownership' }).click();
		await expect(
			page.getByRole('link', { name: 'Add the discord.sh bot first' }),
		).toHaveAttribute('href', /oauth2\/authorize/);
		await page.getByRole('button', { name: 'Verify ownership' }).click();
		await expect(page.locator('.dsh-toast-success')).toHaveText(
			'Verified. It has the badge now.',
		);
		await expect(article).not.toContainText('for the Verified badge');
	});

	test('nothing a visitor does is offered on a hidden listing', async ({
		page,
	}) => {
		await signIn(page);
		await stub(page, {
			get: { json: listing({ is_owner: true, status: 3 }) },
		});
		await page.goto('/s/anime-lounge');
		await expect(page.locator('article')).toContainText('Hidden by staff');
		await expect(page.getByRole('button', { name: 'Vote' })).toHaveCount(0);
		await expect(page.getByRole('button', { name: 'Bump' })).toHaveCount(0);
	});

	test('the owner edits in the dashboard and replies to reviews', async ({
		page,
	}) => {
		await signIn(page);
		const sent = await stub(page, {
			get: { json: listing({ is_owner: true }) },
			reviews: [review(1), review(2, { reply: 'Thanks!' })],
		});
		await page.goto('/s/anime-lounge');
		await expect(
			page.getByRole('link', { name: 'Edit in dashboard' }),
		).toHaveAttribute('href', '/dashboard/');
		await expect(
			page.getByRole('button', { name: 'Save review' }),
		).toHaveCount(0);

		const first = page.locator('[data-review="r1"]');
		await first.getByRole('button', { name: 'Reply' }).click();
		await first
			.getByRole('textbox', { name: 'Your reply' })
			.fill('Glad you came');
		await first.getByRole('button', { name: 'Save reply' }).click();
		await expect(first).toContainText('Owner reply');
		await expect(first).toContainText('Glad you came');
		await expect(page.locator('.dsh-toast')).toHaveText('Reply saved.');
		expect(posts(sent, '/reviews/r1/reply')[0]).toMatchObject({
			method: 'PUT',
			body: { reply: 'Glad you came' },
		});
		await expect(page.locator('[data-review="r2"]')).toContainText(
			'Thanks!',
		);
	});
});

test.describe('A listing description', () => {
	const rich = [
		'## What we do',
		'We watch **every** episode, *together*, and _talk_ about it.',
		'',
		'- Friday watch parties',
		'- A `!schedule` command',
		'',
		'1. Join',
		'2. Say hi',
		'',
		'> Best server ever',
		'',
		'Rules: [our rules](https://anime.example/rules) or https://anime.example/faq.',
		'Not links: [click](javascript:alert(1)) and [plain](http://insecure.example/).',
		'Typed: <script>alert(1)</script> <b>no</b>',
		'',
		'```',
		'**not bold** in code',
		'```',
	].join('\n');

	test('is formatted, and only https links are links', async ({ page }) => {
		await stub(page, { get: { json: listing({ description: rich }) } });
		await page.goto('/s/anime-lounge');
		const about = page.locator('.dsl-about .dsl-prose');
		await expect(about.locator('h3')).toHaveText('What we do');
		await expect(about.locator('strong')).toHaveText('every');
		await expect(about.locator('em')).toHaveText(['together', 'talk']);
		await expect(about.locator('ul > li')).toHaveText([
			'Friday watch parties',
			'A !schedule command',
		]);
		await expect(about.locator('ul code')).toHaveText('!schedule');
		await expect(about.locator('ol > li')).toHaveText(['Join', 'Say hi']);
		await expect(about.locator('blockquote')).toHaveText(
			'Best server ever',
		);

		const links = about.locator('a');
		await expect(links).toHaveCount(2);
		await expect(links.nth(0)).toHaveText('our rules');
		await expect(links.nth(0)).toHaveAttribute(
			'href',
			'https://anime.example/rules',
		);
		await expect(links.nth(0)).toHaveAttribute(
			'rel',
			'noopener nofollow ugc',
		);
		await expect(links.nth(0)).toHaveAttribute('target', '_blank');
		await expect(links.nth(1)).toHaveAttribute(
			'href',
			'https://anime.example/faq',
		);
		await expect(about).toContainText('[click](javascript:alert(1))');
		await expect(about).toContainText('[plain](http://insecure.example/)');

		await expect(about).toContainText(
			'<script>alert(1)</script> <b>no</b>',
		);
		await expect(about.locator('script, b')).toHaveCount(0);
		await expect(about.locator('pre code')).toHaveText(
			'**not bold** in code',
		);
	});

	test('review text is formatted the same way', async ({ page }) => {
		await stub(page, {
			reviews: [
				review(1, {
					body: 'So **good**\n- chill\n- kind',
					reply: '*Thanks*',
				}),
			],
		});
		await page.goto('/s/anime-lounge');
		const r = page.locator('[data-review="r1"]');
		await expect(r.locator('.dsl-prose strong')).toHaveText('good');
		await expect(r.locator('li')).toHaveText(['chill', 'kind']);
		await expect(r.locator('.dsl-owner-reply em')).toHaveText('Thanks');
	});
});

test.describe('The server copy', () => {
	/** The page as discordsh-web writes it, cut to what the islands touch. */
	const serverCopy = (seed: unknown) =>
		`data-listing-ssr><script type="application/json" data-listing-json>${JSON.stringify(
			seed,
		).replace(/</g, '\\u003c')}</script>` +
		`<article class="dsl-page" data-listing="${ID}"><h1>Server copy</h1>` +
		'<div class="dsl-primary"><div data-slot="vote"><button type="button" class="dsl-btn dsl-vote">Stand-in</button></div></div>' +
		'<div data-slot="tools"></div><div data-slot="status"></div>' +
		'<div data-slot="reviews"><section class="dsl-reviews"><h2>Reviews</h2></section></div>' +
		'<div data-slot="report"></div><div data-slot="related"></div></article></div>';

	async function serve(page: Page, html: string) {
		await page.route(`**/s/${ID}`, async (route) => {
			const response = await route.fetch();
			const body = (await response.text()).replace(
				'data-listing-ssr></div>',
				html,
			);
			await route.fulfill({ response, body });
		});
	}

	test('is the page: the islands fill its slots and never replace it', async ({
		page,
	}) => {
		const sent = await stub(page);
		await serve(
			page,
			serverCopy({
				load: { state: 'ok', listing: listing() },
				reviews: { reviews: [review(1)], total: 1 },
			}),
		);
		await page.goto(`/s/${ID}`);

		const article = page.locator(`[data-listing="${ID}"]`);
		await expect(page.getByRole('button', { name: /^Vote/ })).toContainText(
			'120',
		);
		await expect(page.getByText('Stand-in')).toHaveCount(0);
		await expect(page.getByRole('button', { name: 'Share' })).toBeVisible();
		await expect(article.locator('[data-review="r1"]')).toContainText(
			'Great 1',
		);
		await expect(
			page.getByRole('button', { name: /Report this listing/ }),
		).toBeVisible();
		await expect(article.getByRole('heading', { level: 1 })).toHaveText(
			'Server copy',
		);
		await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1);
		await expect(page.locator('[data-listing-ssr]')).toHaveCount(1);
		await expect(page.getByText('Loading…')).toHaveCount(0);
		await expect(page).toHaveURL(/\/s\/anime-lounge$/);
		await expect.poll(() => posts(sent, '/events').length).toBe(1);

		// A visitor is shown what the server wrote: neither the listing nor its
		// reviews are asked for again.
		expect(
			sent.filter(
				(s) =>
					s.method === 'GET' &&
					/^\/api\/v1\/ballot\/listings\/[^/]+(\/reviews)?$/.test(
						s.path,
					),
			),
		).toHaveLength(0);
	});

	test('a not-found the server wrote stays the page', async ({ page }) => {
		const sent = await stub(page);
		await serve(
			page,
			'data-listing-ssr><script type="application/json" data-listing-json>{"load":{"state":"missing"},"reviews":null}</script>' +
				'<div class="dsl-panel dsl-gone"><h1>Nothing listed here</h1></div></div>',
		);
		await page.goto(`/s/${ID}`);
		await expect(
			page.getByRole('heading', { name: 'Nothing listed here' }),
		).toBeVisible();
		await page.waitForTimeout(500);
		await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1);
		expect(sent.filter((s) => s.method === 'GET')).toHaveLength(0);
	});
});

test.describe('On a phone', () => {
	const long = 'https://example.com/' + 'a-very-long-path-segment'.repeat(6);
	for (const width of [320, 360, 390]) {
		test(`nothing is wider than a ${width}px screen`, async ({ page }) => {
			await page.setViewportSize({ width, height: 800 });
			await signIn(page);
			await stub(page, {
				get: {
					json: listing({
						is_owner: true,
						verified: false,
						status: 1,
						my_vote_at: new Date().toISOString(),
						tags: [
							'anime',
							'watch-party',
							'subtitles',
							'friday-nights',
						],
						website_url: long,
						description: `# Welcome\n\nRead ${long}\n\n\`\`\`\n${'x'.repeat(120)}\n\`\`\`\n\n- ${'Supercalifragilistic'.repeat(4)}`,
					}),
				},
				reviews: [
					review(1, { body: 'w'.repeat(90), reply: 'r'.repeat(90) }),
				],
				related: {
					json: {
						listings: [
							listing({
								listing_id: '9',
								slug: null,
								name: 'Other',
							}),
						],
						total: 1,
					},
				},
			});
			await page.goto(`/s/${ID}`);
			await expect(page.locator(`[data-listing="${ID}"]`)).toBeVisible();
			await page.getByText('Add a vote badge').click();
			await page.waitForTimeout(500);
			const sizes = await page.evaluate(() => ({
				screen: document.documentElement.clientWidth,
				page: document.body.scrollWidth,
			}));
			expect(sizes.page).toBe(sizes.screen);

			const social = page
				.locator('.footer-socials [data-stt-root]')
				.last();
			await social.locator('[data-stt-trigger]').focus();
			const panel = social.locator('[data-stt-panel]');
			await expect(panel).toBeVisible();
			await expect
				.poll(async () => {
					const r = (await panel.boundingBox())!;
					return r.x >= 0 && r.x + r.width <= width;
				})
				.toBe(true);
		});
	}
});
