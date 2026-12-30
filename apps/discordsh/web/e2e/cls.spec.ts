import { test, expect, type Page } from '@playwright/test';

/** The front page holds still while ballot's answers land, however they land. */

const BUDGET = 0.01;

const VIEWPORTS = [
	{ name: 'desktop', width: 1280, height: 800 },
	{ name: 'mobile', width: 390, height: 844 },
];

const server = (n: number) => ({
	server_id: `90000000000000000${n}`,
	name: `Guild ${n}`,
	summary: `Summary ${n}`,
	icon_url: null,
	banner_url: null,
	invite_code: `guild${n}`,
	categories: [1, 4],
	tags: [],
	vote_count: 100 - n,
	month_votes: 50 - n,
	member_count: 1200 * n,
	is_online: true,
});

const featured = {
	listing_id: '900000000000000009',
	slug: 'featured',
	name: 'Featured guild',
	summary: 'A featured summary',
	icon_url: null,
	month_votes: 12,
	member_count: 3400,
};

type Answer = {
	status?: number;
	json?: { servers?: unknown[]; [key: string]: unknown };
};

const guilds = (count: number): Answer => ({
	json: {
		servers: Array.from({ length: count }, (_, i) => server(i + 1)),
		total: count,
	},
});
const extras = {
	listings: { json: { listings: [featured] } },
	tags: { json: { tags: [{ tag: 'gaming' }, { tag: 'chill' }] } },
};
const noExtras = {
	listings: { json: { listings: [] } },
	tags: { json: { tags: [] } },
};

const CASES: Record<
	string,
	{ servers: Answer; listings: Answer; tags: Answer }
> = {
	'a full directory': { servers: guilds(9), ...extras },
	'a short directory': { servers: guilds(2), ...noExtras },
	'an empty directory': { servers: guilds(0), ...noExtras },
	'a failing directory': {
		servers: { status: 502 },
		listings: { status: 502 },
		tags: { status: 502 },
	},
};

async function watchShifts(page: Page) {
	await page.addInitScript(() => {
		const seen: { value: number; nodes: string[] }[] = [];
		Object.assign(window, { __shifts: seen });
		new PerformanceObserver((list) => {
			for (const entry of list.getEntries()) {
				const shift = entry as PerformanceEntry & {
					value: number;
					hadRecentInput: boolean;
					sources: { node: Node | null }[];
				};
				if (shift.hadRecentInput) continue;
				seen.push({
					value: shift.value,
					nodes: shift.sources.map(({ node }) =>
						node instanceof Element
							? `${node.tagName.toLowerCase()}.${node.className}`
							: String(node?.nodeName),
					),
				});
			}
		}).observe({ type: 'layout-shift', buffered: true });
	});
}

const settle = (page: Page) =>
	page.evaluate(
		() =>
			new Promise<void>((done) =>
				requestAnimationFrame(() => setTimeout(done, 300)),
			),
	);

const directoryTop = (page: Page) =>
	page
		.locator('#directory')
		.evaluate((el) => el.getBoundingClientRect().top + window.scrollY);

for (const viewport of VIEWPORTS) {
	test.describe(`Front page, ${viewport.name}`, () => {
		test.use({
			viewport: { width: viewport.width, height: viewport.height },
		});

		for (const [name, answer] of Object.entries(CASES)) {
			test(`${name} lands without a shift`, async ({ page }) => {
				let release = () => {};
				const held = new Promise<void>((done) => (release = done));
				await page.route('**/api/v1/ballot/**', async (route) => {
					await held;
					const url = new URL(route.request().url());
					const path = url.pathname;
					const { status = 200, json = {} }: Answer = path.endsWith(
						'/listings',
					)
						? answer.listings
						: path.endsWith('/tags')
							? answer.tags
							: path.endsWith('/servers')
								? answer.servers
								: {};
					const limit =
						Number(url.searchParams.get('limit')) || undefined;
					await route.fulfill({
						status,
						json: json.servers
							? { ...json, servers: json.servers.slice(0, limit) }
							: json,
					});
				});
				await watchShifts(page);
				await page.goto('/');
				await expect(
					page.locator('#directory astro-island > *').first(),
				).toBeAttached();
				await settle(page);
				const before = await directoryTop(page);

				const landed = Promise.all(
					['/listings', '/tags'].map((path) =>
						page.waitForResponse((r) =>
							new URL(r.url()).pathname.endsWith(
								`/ballot${path}`,
							),
						),
					),
				);
				release();
				await expect(
					page.locator('[data-board] .board-skel'),
				).toHaveCount(0);
				await landed;
				await settle(page);

				expect
					.soft(Math.abs((await directoryTop(page)) - before))
					.toBeLessThan(1);
				if (answer.listings === extras.listings) {
					const rail = page.locator('[data-featured]');
					await expect(rail).toContainText(featured.name);
					await expect(page.locator('[data-tags] a')).toHaveCount(2);
					expect(
						await rail.evaluate(
							(el) => el.getBoundingClientRect().top,
						),
					).toBeGreaterThan(before);
				}
				const shifts = await page.evaluate(
					() =>
						(window as unknown as { __shifts: { value: number }[] })
							.__shifts,
				);
				const total = shifts.reduce((sum, s) => sum + s.value, 0);
				expect(total, JSON.stringify(shifts)).toBeLessThan(BUDGET);
			});
		}
	});
}
