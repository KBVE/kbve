import { test, expect, type Page } from '@playwright/test';

// The page asks the live door; every test answers for it, so nothing here
// depends on who is hosting right now.
const DOOR = 'https://wss.rareicon.com/lobbies';

const answer = (page: Page, status: number, body: unknown) =>
	page.route(DOOR, (route) =>
		route.fulfill({
			status,
			contentType: 'application/json',
			headers: { 'access-control-allow-origin': '*' },
			body: JSON.stringify(body),
		}),
	);

const room = {
	app_id: 3791950,
	lobby_id: '109775241000000001',
	host_steamid: '76561197960287930',
	host_name: 'alice',
	seats_taken: 2,
	seats_total: 4,
	started: false,
	protocol: '1234',
	mode: 'coop',
	world: 'Hollow Reach',
	seed: null,
	age_seconds: 130,
	join_url: 'steam://joinlobby/3791950/109775241000000001/76561197960287930',
};

test.describe('/lobbies/', () => {
	test('lists each open room with a link that joins it in Steam', async ({ page }) => {
		await answer(page, 200, {
			lobbies: [
				room,
				{
					...room,
					app_id: 2238370,
					lobby_id: '109775241000000002',
					host_steamid: '76561197960287931',
					host_name: 'bob',
					world: null,
					started: true,
				},
			],
		});
		const response = await page.goto('/lobbies/');
		expect(response?.status()).toBe(200);

		const rows = page.getByRole('list', { name: 'Open rooms' }).getByRole('listitem');
		await expect(rows).toHaveCount(2);

		const alice = rows.filter({ hasText: 'alice' });
		await expect(alice).toContainText('Hollow Reach');
		await expect(alice).toContainText('2 of 4');
		await expect(alice).toContainText('Gathering');
		await expect(alice).toContainText('Demo');
		await expect(alice).toContainText('2 minutes ago');
		await expect(alice.getByRole('link', { name: 'Join in Steam' })).toHaveAttribute(
			'href',
			'steam://joinlobby/3791950/109775241000000001/76561197960287930',
		);

		const bob = rows.filter({ hasText: 'bob' });
		await expect(bob).toContainText('Started');
		await expect(bob).toContainText('Full game');
		await expect(bob.getByRole('link', { name: 'Join in Steam' })).toHaveAttribute(
			'href',
			'steam://joinlobby/2238370/109775241000000002/76561197960287931',
		);

		await expect(page.getByText('No open rooms right now')).toBeHidden();
	});

	test('says so when nobody is hosting', async ({ page }) => {
		await answer(page, 200, { lobbies: [] });
		await page.goto('/lobbies/');

		await expect(page.getByText('No open rooms right now. Host one in the game and set Who can join to Anyone.')).toBeVisible();
		await expect(page.getByRole('link', { name: 'Join in Steam' })).toHaveCount(0);
	});

	test('says so when the server does not answer', async ({ page }) => {
		await answer(page, 503, {});
		await page.goto('/lobbies/');

		await expect(page.getByText('The game server did not answer, so the rooms cannot be listed.', { exact: false })).toBeVisible();
		await expect(page.getByText('No open rooms right now')).toBeHidden();
	});

	test('points a player without the game at the demo', async ({ page }) => {
		await answer(page, 200, { lobbies: [] });
		await page.goto('/lobbies/');

		await expect(page.locator('.ri-lobbies a[href="/steam/"]')).toBeVisible();
	});

	test('is reached from /steam/ and from the landing', async ({ page }) => {
		for (const path of ['/steam/', '/']) {
			await page.goto(path);
			await expect(page.locator('a[href="/lobbies/"]', { hasText: 'See the open rooms' })).toBeVisible();
		}
	});
});
