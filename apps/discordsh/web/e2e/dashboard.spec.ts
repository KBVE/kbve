import type { MarketMyListing } from '@kbve/proto/wallet-schema';
import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** The owner's tools on each listing, with ballot stubbed. */

const SERVER = '900000000000000001';
const BOT = '900000000000000002';

const listing = (extra: Record<string, unknown> = {}) => ({
	listing_id: SERVER,
	kind: 'server',
	slug: 'our-guild',
	name: 'Our Guild',
	summary: 'A guild',
	description: null,
	icon_url: null,
	banner_url: null,
	categories: [1],
	tags: ['chill'],
	invite_code: 'ours',
	vote_count: 7,
	status: 1,
	verified_at: '2026-10-29T10:00:00+00:00',
	created_at: '2026-10-29T10:00:00+00:00',
	latest_month: [],
	language: 'en',
	invite_dead: false,
	...extra,
});

async function me(
	page: Page,
	listings: Record<string, unknown>[],
	staff = false,
) {
	await page.route('**/api/v1/ballot/me', (route) =>
		route.fulfill({ json: { listings, votes: [], staff } }),
	);
}

function today(offset = 0): string {
	return new Date(Date.now() - offset * 86_400_000)
		.toISOString()
		.slice(0, 10);
}

test.describe('Dashboard tools', () => {
	test('before the directory migration only edit and verify show', async ({
		page,
	}) => {
		await signIn(page);
		const { language: _l, invite_dead: _d, ...old } = listing();
		await me(page, [old]);
		await page.goto('/dashboard/');
		const item = page.locator(`[data-db-listing="${SERVER}"]`);
		await expect(item.getByRole('button', { name: 'Edit' })).toBeVisible();
		await expect(item.getByLabel('Language')).toHaveCount(0);
		await expect(item.getByRole('button', { name: 'Stats' })).toHaveCount(
			0,
		);
		await expect(item.locator('[data-db-page]')).toHaveCount(0);
		await expect(page.getByRole('link', { name: 'Staff' })).toHaveCount(0);
	});

	test('links the public page, warns of a dead invite, saves a language', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing({ invite_dead: true })]);
		let body: unknown = null;
		await page.route(
			`**/api/v1/ballot/listings/${SERVER}/language`,
			(route) => {
				expect(route.request().method()).toBe('PUT');
				body = route.request().postDataJSON();
				return route.fulfill({
					json: { success: true, message: 'Language saved.' },
				});
			},
		);
		await page.goto('/dashboard/');
		const item = page.locator(`[data-db-listing="${SERVER}"]`);

		await expect(item.locator('[data-db-page]')).toHaveAttribute(
			'href',
			'/s/our-guild/',
		);
		await expect(item.locator('[data-db-dead]')).toContainText(
			'invite is dead',
		);
		await item
			.locator('[data-db-dead]')
			.getByRole('button', { name: 'Update it' })
			.click();
		await expect(item.locator('#sf-invite')).toBeVisible();

		await item.getByLabel('Language', { exact: true }).selectOption('de');
		await expect(page.locator('.dsh-toast-success')).toHaveText(
			'Language set to Deutsch.',
		);
		expect(body).toEqual({ language: 'de' });
	});

	test('a refused language goes back to what it was', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route(
			`**/api/v1/ballot/listings/${SERVER}/language`,
			(route) =>
				route.fulfill({
					status: 503,
					json: { error: 'Not available yet' },
				}),
		);
		await page.goto('/dashboard/');
		const select = page.getByLabel('Language', { exact: true });
		await select.selectOption('fr');
		await expect(page.locator('.dsh-toast-error')).toHaveText(
			'Not available yet.',
		);
		await expect(select).toHaveValue('en');
	});

	test('stats chart every day, with totals', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route(
			`**/api/v1/ballot/listings/${SERVER}/stats?days=30`,
			(route) =>
				route.fulfill({
					json: {
						days: [
							{
								day: today(3),
								views: 10,
								joins: 2,
								votes: 1,
								bumps: 0,
							},
							{
								day: today(0),
								views: 5,
								joins: 1,
								votes: 0,
								bumps: 0,
							},
						],
					},
				}),
		);
		await page.goto('/dashboard/');
		await page.getByRole('button', { name: 'Stats' }).click();

		const views = page.locator('[data-db-metric="views"]');
		await expect(views.locator('strong')).toHaveText('15');
		await expect(views.locator('rect')).toHaveCount(30);
		await expect(views.getByRole('img')).toHaveAttribute(
			'aria-label',
			/Views: 15 in the last 30 days, most on .* \(10\)/,
		);
		await expect(
			page.locator('[data-db-metric="bumps"] svg'),
		).toHaveAttribute('aria-label', 'Bumps: none in the last 30 days');
	});

	test('panels say so when the feature is not live', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route(`**/api/v1/ballot/listings/${SERVER}/**`, (route) =>
			route.fulfill({
				status: 503,
				json: { error: 'Not available yet' },
			}),
		);
		await page.goto('/dashboard/');
		await page.getByRole('button', { name: 'Stats' }).click();
		await expect(
			page.getByText('Stats are not available yet.'),
		).toBeVisible();
		await page.getByRole('button', { name: 'Webhook' }).click();
		await expect(
			page.getByText('Vote webhooks are not available yet.'),
		).toBeVisible();
	});

	test('the webhook saves, rotates and keeps its secret masked', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		const puts: unknown[] = [];
		let secret = 'a'.repeat(64);
		let saved = 'https://example.com/hook';
		await page.route(
			`**/api/v1/ballot/listings/${SERVER}/hook`,
			(route) => {
				if (route.request().method() === 'PUT') {
					const body = route.request().postDataJSON();
					puts.push(body);
					if (body.rotate) secret = 'b'.repeat(64);
					saved = body.webhook_url;
					return route.fulfill({
						json: { success: true, message: 'Webhook saved.' },
					});
				}
				return route.fulfill({
					json: {
						webhook_url: saved,
						secret,
						last_status: 500,
						last_at: '2026-10-29T10:00:00+00:00',
						failures: 3,
					},
				});
			},
		);
		await page.goto('/dashboard/');
		await page.getByRole('button', { name: 'Webhook' }).click();

		const hook = page.locator('[data-db-hook]');
		await expect(hook.getByLabel('Webhook URL')).toHaveValue(
			'https://example.com/hook',
		);
		await expect(hook).toContainText('Authorization: <secret>');
		await expect(hook.locator('[data-db-delivery]')).toContainText(
			'HTTP 500',
		);
		await expect(hook.locator('[data-db-delivery]')).toContainText(
			'3 failed in a row',
		);
		await expect(hook.locator('[data-db-secret]')).not.toContainText(
			'aaaa',
		);
		await expect(hook.getByText('curl')).toHaveCount(0);

		await hook.getByRole('button', { name: 'Show' }).click();
		await expect(hook.locator('[data-db-secret]')).toHaveText(secret);

		await hook
			.getByLabel('Webhook URL')
			.fill('https://discord.com/api/webhooks/1/x');
		await hook.getByRole('button', { name: 'Save' }).click();
		await expect(page.locator('.dsh-toast')).toHaveText('Webhook saved.');

		await hook.getByLabel('Webhook URL').fill('https://half.typed');
		await hook.getByRole('button', { name: 'Rotate' }).click();
		await expect(hook.locator('[data-db-secret]')).toHaveText(
			'b'.repeat(64),
		);
		expect(puts).toEqual([
			{
				webhook_url: 'https://discord.com/api/webhooks/1/x',
				rotate: false,
			},
			{
				webhook_url: 'https://discord.com/api/webhooks/1/x',
				rotate: true,
			},
		]);
	});

	test('a bot shows how to post its server count', async ({ page }) => {
		await signIn(page);
		await me(page, [
			listing({
				listing_id: BOT,
				kind: 'bot',
				slug: null,
				invite_code: null,
			}),
		]);
		await page.route(`**/api/v1/ballot/listings/${BOT}/hook`, (route) =>
			route.fulfill({
				json: {
					webhook_url: null,
					secret: 's3cret',
					last_status: null,
					last_at: null,
					failures: 0,
				},
			}),
		);
		await page.goto('/dashboard/');
		const item = page.locator(`[data-db-listing="${BOT}"]`);
		await expect(item.locator('[data-db-page]')).toHaveAttribute(
			'href',
			`/s/${BOT}/`,
		);
		await item.getByRole('button', { name: 'Webhook' }).click();
		await expect(item.locator('[data-db-delivery]')).toHaveText(
			'Nothing delivered yet.',
		);
		await expect(item.locator('pre')).toContainText(
			`https://discord.sh/api/v1/ballot/bots/${BOT}/stats`,
		);
		await expect(item.locator('pre')).toContainText('"server_count"');
	});

	test('the badge panel gives a ready snippet', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.goto('/dashboard/');
		await page.getByRole('button', { name: 'Badge' }).click();
		await expect(page.locator('[data-db-badge]')).toContainText(
			`[![discord.sh votes](https://discord.sh/api/v1/ballot/listings/${SERVER}/badge.svg)](https://discord.sh/s/our-guild/)`,
		);
	});

	test('staff get a link to the queue', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()], true);
		await page.goto('/dashboard/');
		await expect(page.getByRole('link', { name: 'Staff' })).toHaveAttribute(
			'href',
			'/staff/',
		);
	});

	test('a bot is edited with PUT /bots and its stored fields', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [
			listing({
				listing_id: BOT,
				kind: 'bot',
				slug: 'helper',
				invite_code: null,
			}),
		]);
		await page.route(`**/api/v1/ballot/listings/${BOT}`, (route) =>
			route.fulfill({
				json: {
					...listing({
						listing_id: BOT,
						kind: 'bot',
						slug: 'helper',
					}),
					prefix: '!',
					support_invite: 'help',
					website_url: 'https://helper.example',
					source_url: null,
					invite_permissions: 8,
				},
			}),
		);
		let saved: Record<string, unknown> | null = null;
		await page.route(`**/api/v1/ballot/bots/${BOT}`, (route) => {
			expect(route.request().method()).toBe('PUT');
			saved = route.request().postDataJSON();
			return route.fulfill({
				json: { success: true, bot_id: BOT, message: 'Bot updated.' },
			});
		});
		await page.goto('/dashboard/');
		const item = page.locator(`[data-db-listing="${BOT}"]`);
		await item.getByRole('button', { name: 'Edit' }).click();
		await expect(item.locator('#bf-prefix')).toHaveValue('!');
		await item.locator('#bf-summary').fill('Helps');
		await item.getByRole('button', { name: 'Save changes' }).click();
		await expect(item.getByRole('status').first()).toHaveText('Saved.');
		expect(saved).toMatchObject({
			bot_id: BOT,
			summary: 'Helps',
			slug: 'helper',
			language: 'en',
			prefix: '!',
			support_invite: 'help',
			website_url: 'https://helper.example',
			invite_permissions: 8,
			categories: [1],
			tags: ['chill'],
		});
		expect(saved).not.toHaveProperty('captcha_token');
	});
});

test.describe('Vanity names', () => {
	const vanity = (extra: Record<string, unknown> = {}) => ({
		name: 'mc',
		listing_id: SERVER,
		listing_name: 'Our Guild',
		paid_until: new Date(Date.now() + 20 * 86_400_000).toISOString(),
		state: 'active',
		rent: 1000,
		for_sale: false,
		item_id: 'i1',
		...extra,
	});

	test('before the migration the panel stays away', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({
				status: 503,
				json: { error: 'Not available yet' },
			}),
		);
		await page.goto('/dashboard/');
		await expect(
			page.locator(`[data-db-listing="${SERVER}"]`),
		).toBeVisible();
		await expect(
			page.getByRole('heading', { name: 'Your names' }),
		).toHaveCount(0);
	});

	test('a short name is checked, priced and claimed', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		let held: unknown[] = [];
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: held } }),
		);
		await page.route('**/api/v1/ballot/vanities/*', (route) => {
			const name = new URL(route.request().url()).pathname
				.split('/')
				.pop();
			return route.fulfill({
				json:
					name === 'minecraft'
						? {
								name,
								available: false,
								rent: null,
								message: 'That name is reserved.',
							}
						: {
								name,
								available: true,
								rent: 300,
								message: `discord.sh/${name} is available for 300 credits a month.`,
							},
			});
		});
		let claimed: unknown = null;
		await page.route('**/api/v1/ballot/vanities', (route) => {
			claimed = route.request().postDataJSON();
			held = [vanity({ name: 'abc', rent: 300 })];
			return route.fulfill({
				json: {
					success: true,
					name: 'abc',
					message: 'discord.sh/abc is yours, paid until 30 Nov 2026.',
				},
			});
		});
		await page.goto('/dashboard/');

		const field = page.getByLabel('Name to claim');
		await field.fill('minecraft');
		await expect(page.getByText('That name is reserved.')).toBeVisible();
		await expect(
			page.getByRole('button', { name: /^Claim for/ }),
		).toHaveCount(0);

		await field.fill('ABC');
		await expect(field).toHaveValue('abc');
		await page
			.getByRole('button', { name: 'Claim for 300 credits' })
			.click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'discord.sh/abc is yours',
		);
		expect(claimed).toEqual({ name: 'abc', listing_id: SERVER });
		await expect(page.locator('[data-db-vanity="abc"]')).toBeVisible();
	});

	const offerFree = (page: Page) =>
		page.route('**/api/v1/ballot/vanities/*', (route) => {
			const name = new URL(route.request().url()).pathname
				.split('/')
				.pop();
			return route.fulfill({
				json: {
					name,
					available: true,
					rent: 0,
					message: `discord.sh/${name} is available at no cost while it points at a live listing.`,
				},
			});
		});

	test('a long name is claimed for nothing, pointed at a listing', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		let held: unknown[] = [];
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: held } }),
		);
		await offerFree(page);
		let claimed: unknown = null;
		await page.route('**/api/v1/ballot/vanities', (route) => {
			claimed = route.request().postDataJSON();
			held = [vanity({ name: 'longname', rent: 0, paid_until: null })];
			return route.fulfill({
				json: {
					success: true,
					name: 'longname',
					message:
						'discord.sh/longname is yours for as long as it points at a live listing.',
				},
			});
		});
		await page.goto('/dashboard/');

		await page.getByLabel('Name to claim').fill('longname');
		await expect(page.getByText('is available at no cost')).toBeVisible();
		await expect(
			page.getByRole('button', { name: /^Claim for/ }),
		).toHaveCount(0);
		await page.getByRole('button', { name: 'Claim it' }).click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'discord.sh/longname is yours',
		);
		expect(claimed).toEqual({ name: 'longname', listing_id: SERVER });

		const row = page.locator('[data-db-vanity="longname"]');
		await expect(row).toContainText(
			'No rent while it points at a live listing',
		);
		await expect(row.getByRole('button', { name: /^Renew/ })).toHaveCount(
			0,
		);
		await expect(row.getByLabel('Months to renew')).toHaveCount(0);
		await expect(row.getByRole('button', { name: 'Sell' })).toHaveCount(0);
	});

	test('a long name waits for a listing to point at', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: [] } }),
		);
		await offerFree(page);
		await page.goto('/dashboard/');

		await page.getByLabel('Name to claim').fill('longname');
		const claim = page.getByRole('button', { name: 'Claim it' });
		await expect(claim).toBeEnabled();
		await page.getByLabel('Point it at').selectOption('');
		await expect(claim).toBeDisabled();
		await expect(
			page.getByText(
				'This name has to point at one of your live listings.',
			),
		).toBeVisible();
	});

	test('a long name pointing at nothing says when it goes', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({
				json: {
					vanities: [
						vanity({
							name: 'longname',
							rent: 0,
							listing_id: null,
							listing_name: null,
							state: 'grace',
							paid_until: new Date(
								Date.now() - 2 * 86_400_000,
							).toISOString(),
						}),
					],
				},
			}),
		);
		await page.goto('/dashboard/');
		const row = page.locator('[data-db-vanity="longname"]');
		await expect(row).toContainText('No live listing');
		await expect(row).toContainText(
			/Point it at a live listing by .* released/,
		);
		await expect(row).not.toContainText('Rent');
		await expect(
			row.getByRole('link', { name: 'discord.sh/longname' }),
		).toHaveCount(0);
	});

	test('a held name is renewed, re-pointed and sold', async ({ page }) => {
		await signIn(page);
		await me(page, [
			listing(),
			listing({ listing_id: BOT, kind: 'bot', name: 'Our Bot' }),
		]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: [vanity()] } }),
		);
		const sent: { path: string; body: unknown }[] = [];
		await page.route('**/api/v1/ballot/vanities/mc/**', (route) => {
			sent.push({
				path: new URL(route.request().url()).pathname,
				body: route.request().postDataJSON(),
			});
			return route.fulfill({
				json: { success: true, message: 'Done it.' },
			});
		});
		await page.goto('/dashboard/');

		const row = page.locator('[data-db-vanity="mc"]');
		await expect(
			row.getByRole('link', { name: 'discord.sh/mc' }),
		).toHaveAttribute('href', '/mc');
		await expect(row).toContainText('1,000 credits a month');
		await row.getByLabel('Months to renew').selectOption('3');
		await row
			.getByRole('button', { name: 'Renew for 3,000 credits' })
			.click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'Done it.',
		);
		await row.getByLabel('Where discord.sh/mc points').selectOption(BOT);
		await expect.poll(() => sent.length).toBe(2);
		expect(sent).toEqual([
			{
				path: '/api/v1/ballot/vanities/mc/renew',
				body: {
					months: 3,
					idempotency_key: expect.any(String),
					expected_total: 3000,
					expected_currency: 'credits',
				},
			},
			{
				path: '/api/v1/ballot/vanities/mc/listing',
				body: { listing_id: BOT },
			},
		]);
	});

	test('a renewal at a changed rent is refused, priced again and asked again', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: [vanity()] } }),
		);
		const sent: { idempotency_key: string; expected_total: number }[] = [];
		await page.route('**/api/v1/ballot/vanities/mc/renew', (route) => {
			sent.push(route.request().postDataJSON());
			return sent.length === 1
				? route.fulfill({
						status: 400,
						json: {
							success: false,
							message: 'This is not the price you were shown.',
							price_changed: {
								rent: 1500,
								total: 4500,
								currency: 'credits',
							},
						},
					})
				: route.fulfill({
						json: { success: true, message: 'Renewed.' },
					});
		});
		await page.goto('/dashboard/');
		const row = page.locator('[data-db-vanity="mc"]');
		await row.getByLabel('Months to renew').selectOption('3');
		await row
			.getByRole('button', { name: 'Renew for 3,000 credits' })
			.click();
		await expect(page.locator('.dsh-toast-error')).toContainText(
			'nothing was charged. It is 4,500 credits now',
		);
		await expect(row).toContainText('1,500 credits a month');
		expect(sent).toHaveLength(1);
		await row
			.getByRole('button', { name: 'Renew for 4,500 credits' })
			.click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'Renewed.',
		);
		expect(sent.map((s) => s.expected_total)).toEqual([3000, 4500]);
		expect(sent[1].idempotency_key).not.toBe(sent[0].idempotency_key);
	});

	test('a renewal whose answer was lost is the same order when it is pressed again', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: [vanity()] } }),
		);
		const keys: string[] = [];
		await page.route('**/api/v1/ballot/vanities/mc/renew', (route) => {
			keys.push(route.request().postDataJSON().idempotency_key);
			return keys.length === 1
				? route.abort('connectionreset')
				: route.fulfill({
						json: { success: true, message: 'Renewed.' },
					});
		});
		await page.goto('/dashboard/');
		const renew = page
			.locator('[data-db-vanity="mc"]')
			.getByRole('button', { name: 'Renew for 1,000 credits' });
		await renew.click();
		await expect(page.locator('.dsh-toast-error')).toContainText(
			'will not charge you twice',
		);
		await renew.click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'Renewed.',
		);
		await renew.click();
		await expect.poll(() => keys.length).toBe(3);
		expect(keys[1]).toBe(keys[0]);
		expect(keys[2]).not.toBe(keys[0]);
	});

	for (const { from, answer, says } of [
		{
			from: 'ballot is a refusal',
			answer: { status: 503, json: { error: 'Not available yet' } },
			says: 'Not available yet.',
		},
		{
			from: 'a proxy may follow a renewal that went through',
			answer: {
				status: 503,
				contentType: 'text/html',
				body: '<h1>503</h1>',
			},
			says: 'will not charge you twice',
		},
	])
		test(`a 503 from ${from}`, async ({ page }) => {
			await signIn(page);
			await me(page, [listing()]);
			await page.route('**/api/v1/ballot/me/vanities', (route) =>
				route.fulfill({ json: { vanities: [vanity()] } }),
			);
			await page.route('**/api/v1/ballot/vanities/mc/renew', (route) =>
				route.fulfill(answer),
			);
			await page.goto('/dashboard/');
			await page
				.locator('[data-db-vanity="mc"]')
				.getByRole('button', { name: 'Renew for 1,000 credits' })
				.click();
			await expect(page.locator('.dsh-toast-error')).toContainText(says);
		});

	test('a name past its rent says when it goes', async ({ page }) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({
				json: {
					vanities: [
						vanity({
							state: 'held',
							paid_until: new Date(
								Date.now() - 10 * 86_400_000,
							).toISOString(),
						}),
					],
				},
			}),
		);
		await page.goto('/dashboard/');
		const row = page.locator('[data-db-vanity="mc"]');
		await expect(row).toContainText('Off until renewed');
		await expect(row).toContainText(/Not working; renew by/);
		await expect(
			row.getByRole('link', { name: 'discord.sh/mc' }),
		).toHaveCount(0);
	});

	test('a name is sold on the kbve.com market and taken back off it', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		let forSale = false;
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({
				json: { vanities: [vanity({ for_sale: forSale })] },
			}),
		);
		let listed: Record<string, unknown> | null = null;
		let auth: string | undefined;
		await page.route('https://kbve.com/api/v1/market/listings', (route) => {
			listed = route.request().postDataJSON();
			auth = route.request().headers()['authorization'];
			forSale = true;
			return route.fulfill({ json: { id: 77 } });
		});
		await page.route(
			'https://kbve.com/api/v1/market/me/listings*',
			(route) =>
				route.fulfill({
					json: forSale
						? [
								{
									listing_id: 77,
									item_ref: {
										kind: 'discordsh_vanity',
										id: 'mc',
										qty: 1,
										instance_id: 'i1',
										nbt: null,
									},
									currency: 'khash',
									buy_now_price: 2500,
									min_bid: null,
									current_bid: null,
									current_bid_account: null,
									buyer_account: null,
									listing_status: 'active',
									expires_at: new Date(
										Date.now() + 7 * 86_400_000,
									).toISOString(),
									created_at: new Date().toISOString(),
									settled_at: null,
								} satisfies MarketMyListing,
							]
						: [],
				}),
		);
		let cancelled = false;
		await page.route(
			'https://kbve.com/api/v1/market/listings/77/cancel',
			(route) => {
				cancelled = true;
				forSale = false;
				return route.fulfill({ status: 204, body: '' });
			},
		);
		await page.goto('/dashboard/');

		const row = page.locator('[data-db-vanity="mc"]');
		await row.getByRole('button', { name: 'Sell' }).click();
		const form = row.locator('[data-db-sell]');
		await expect(
			form.getByRole('button', { name: 'List it' }),
		).toBeDisabled();
		await form.getByLabel('Price in KHash').fill('2500');
		await form.getByLabel('How long to list it').selectOption('7');
		await form.getByRole('button', { name: 'List it' }).click();
		await expect(page.locator('.dsh-toast-success')).toContainText(
			'discord.sh/mc is on the market for 2,500 KHash.',
		);
		expect(listed).toMatchObject({
			src_item_id: 'i1',
			qty: 1,
			buy_now_price: 2500,
			min_bid: null,
		});
		expect(auth).toMatch(/^Bearer /);

		await expect(row).toContainText('On the market for 2,500 KHash');
		await expect(
			row.getByRole('link', { name: 'View on the market' }),
		).toHaveAttribute('href', 'https://kbve.com/market/listing/?id=77');
		await row
			.getByRole('button', { name: 'Take it off the market' })
			.click();
		await expect(page.locator('.dsh-toast-success').last()).toContainText(
			'discord.sh/mc is off the market.',
		);
		expect(cancelled).toBe(true);
		await expect(row.getByRole('button', { name: 'Sell' })).toBeVisible();
	});

	test('two-factor accounts are sent to kbve.com to list', async ({
		page,
	}) => {
		await signIn(page);
		await me(page, [listing()]);
		await page.route('**/api/v1/ballot/me/vanities', (route) =>
			route.fulfill({ json: { vanities: [vanity()] } }),
		);
		await page.route('https://kbve.com/api/v1/market/listings', (route) =>
			route.fulfill({
				status: 403,
				json: { error: 'INV30', message: 'mfa_required for listing' },
			}),
		);
		await page.goto('/dashboard/');
		const row = page.locator('[data-db-vanity="mc"]');
		await row.getByRole('button', { name: 'Sell' }).click();
		await row.getByLabel('Price in KHash').fill('10');
		await row.getByRole('button', { name: 'List it' }).click();
		await expect(page.locator('.dsh-toast-error')).toContainText(
			'two-factor sign-in',
		);
	});
});
