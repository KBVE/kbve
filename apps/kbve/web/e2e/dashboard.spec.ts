import { test, expect, type Page } from '@playwright/test';

// Signed out, the home is the page a crawler and a first-time visitor get: the
// public cards read static feeds, and nothing may reach a staff proxy.
const PUBLIC = ['edge', 'security', 'kanban', 'report', 'graph'];
const FEEDS = [
	'/data/dashboard/security.json',
	'/data/dashboard/kanban.json',
	'/data/dashboard/report.json',
	'/data/dashboard/releases.json',
	'/data/dashboard/deps.json',
	'/graphify/projects.json',
];
const STAFF = ['grafana', 'argo', 'rows', 'vm', 'forgejo', 'clickhouse'];

// A local server has no /data/dashboard or services/graph behind it.
async function stubFeeds(page: Page) {
	await page.route('**/data/dashboard/security.json', (r) =>
		r.fulfill({
			json: {
				generated_at: new Date().toISOString(),
				summary: { critical: 7, high: 1, medium: 1, low: 1, info: 0 },
			},
		}),
	);
	await page.route('**/data/dashboard/kanban.json', (r) =>
		r.fulfill({
			json: {
				generated_at: new Date().toISOString(),
				summary: { Todo: 3 },
				project: { total_items: 4242 },
			},
		}),
	);
	await page.route('**/data/dashboard/report.json', (r) =>
		r.fulfill({
			json: {
				generated_at: new Date().toISOString(),
				toolchain: [{ name: 'node', version: '22' }],
				loc_stats: '',
			},
		}),
	);
	await page.route('**/graphify/projects.json', (r) =>
		r.fulfill({
			json: {
				graph: {
					nodes: {
						a: { type: 'library' },
						b: { type: 'application' },
					},
				},
			},
		}),
	);
}

test('signed out: public cards, no staff cards, a sign-in link, no staff proxy', async ({
	page,
}) => {
	const proxied: string[] = [];
	const seen: string[] = [];
	page.on('request', (req) => {
		if (/\/dashboard\/[^/]+\/proxy/.test(req.url())) proxied.push(req.url());
		seen.push(new URL(req.url()).pathname);
	});
	await stubFeeds(page);
	await page.goto('/dashboard/');

	const body = page.locator('#dashboard-home-body');
	await expect(body).toHaveAttribute('data-auth', 'unauthenticated', {
		timeout: 60_000,
	});

	for (const id of PUBLIC) {
		await expect(page.locator(`[data-card="${id}"]`)).toBeVisible();
	}
	for (const id of STAFF) {
		await expect(page.locator(`[data-card="${id}"]`)).toBeHidden();
	}

	// Proves the binder ran on the public cards rather than the frame alone.
	await expect(page.locator('[data-card="kanban"]')).toContainText('4,242');

	const signin = page.locator('.dashboard-home__signin-link');
	await expect(signin).toBeVisible();
	await expect(signin).toHaveAttribute('href', '/login/');

	// Let any late poll fire before the absence is asserted.
	await page.waitForTimeout(1_500);
	expect(proxied, 'staff proxy requests while signed out').toEqual([]);
	for (const feed of FEEDS) {
		expect(
			seen.filter((p) => p === feed),
			`${feed} requested once`,
		).toHaveLength(1);
	}
});

test('stored staff session: frames are reserved from first paint, no values', async ({
	page,
}) => {
	await stubFeeds(page);
	await page.addInitScript(() => {
		localStorage.setItem(
			'sb-auth-token',
			JSON.stringify({ user: { id: 'u1' } }),
		);
		localStorage.setItem(
			'cache:staff:perms',
			JSON.stringify({ user_id: 'u1', bitmask: 1, cached_at: Date.now() }),
		);
	});
	await page.goto('/dashboard/', { waitUntil: 'commit' });
	await page.waitForSelector('[data-card="grafana"]', { state: 'attached' });
	await expect(page.locator('html')).toHaveAttribute('data-staff-hint', '');
	await expect(page.locator('[data-card="grafana"]')).toBeVisible();
	// Counts stand at zero in their reserved slots until a staff fetch lands.
	await expect(page.locator('[data-card="grafana"] [data-svc-metrics] [data-v]').first()).toHaveText('0');
});

test('gameops signed out: sign-in prompt, tiles stay hidden', async ({
	page,
}) => {
	await page.goto('/dashboard/gameops/');
	const panel = page.locator('[data-gameops]');
	await expect(panel).toHaveAttribute('data-go-state', 'unauthenticated', {
		timeout: 60_000,
	});
	await expect(
		page.locator('[data-go-view="unauthenticated"] a'),
	).toHaveAttribute('href', '/login/');
	await expect(page.locator('[data-go-view="staff"]')).toBeHidden();
	await expect(page.locator('[data-go-view="loading"]')).toBeHidden();
});

test('vibeshine signed out: the host panel is HTML and reads unreachable', async ({
	page,
}) => {
	const proxied: string[] = [];
	page.on('request', (req) => {
		if (/\/dashboard\/vibeshine\/proxy/.test(req.url())) proxied.push(req.url());
	});
	await page.goto('/dashboard/vm/win-2-gmktec/');
	const panel = page.locator('[data-vibeshine-host]');
	await expect(panel).toBeVisible();
	await expect(panel.locator('[data-vh-badge]')).toHaveText(
		'host unreachable',
		{ timeout: 60_000 },
	);
	await expect(panel.locator('[data-vh-act]:not([disabled])')).toHaveCount(0);
	await expect(panel.locator('[data-vh-session]')).toBeHidden();
	expect(proxied, 'host proxy requests while signed out').toEqual([]);
});

test('the security page holds what the deps and report pages held', async ({ page }) => {
	await page.goto('/dashboard/security/');
	for (const id of ['advisories', 'dependencies', 'workspace'])
		await expect(page.locator(`#${id}`)).toHaveCount(1);
	for (const [from, to] of [
		['/dashboard/deps/', '#dependencies'],
		['/dashboard/report/', '#workspace'],
	] as const) {
		await page.goto(from);
		await page.waitForURL(`**/dashboard/security/${to}`);
	}
});
