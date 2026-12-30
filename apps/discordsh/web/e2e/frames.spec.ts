import { test, expect, type Page } from '@playwright/test';
import { signIn } from './session';

/** Dashboard and staff hold still while the session and ballot answer. */

const BUDGET = 0.01;

const VIEWPORTS = [
	{ name: 'desktop', width: 1280, height: 800 },
	{ name: 'mobile', width: 390, height: 844 },
];

const owned = (n: number) => ({
	listing_id: `90000000000000000${n}`,
	kind: 'server',
	slug: `guild-${n}`,
	name: `Guild ${n}`,
	summary: `Summary ${n}`,
	description: null,
	icon_url: null,
	banner_url: null,
	categories: [1],
	tags: [],
	invite_code: `guild${n}`,
	vote_count: 7,
	status: 1,
	verified_at: n === 1 ? '2026-10-29T10:00:00+00:00' : null,
	created_at: '2026-10-29T10:00:00+00:00',
	latest_month: [],
});

const queued = (n: number) => ({
	listing_id: `90000000000000001${n}`,
	kind: 'server',
	slug: `queued-${n}`,
	name: `Queued ${n}`,
	summary: 'Waiting',
	icon_url: null,
	status: 2,
	verified_at: null,
	created_at: '2026-10-30T00:00:00+00:00',
	open_reports: 0,
	reasons: [],
	details: [],
	first_report: null,
});

type Case = {
	path: string;
	signedIn: boolean;
	answers: Record<string, unknown>;
};

const CASES: Record<string, Case> = {
	'dashboard, signed out': {
		path: '/dashboard/',
		signedIn: false,
		answers: {},
	},
	'dashboard, nothing listed': {
		path: '/dashboard/',
		signedIn: true,
		answers: { '/me': { listings: [], votes: [], staff: false } },
	},
	'dashboard, two listings': {
		path: '/dashboard/',
		signedIn: true,
		answers: {
			'/me': { listings: [owned(1), owned(2)], votes: [], staff: false },
		},
	},
	'dashboard, staff': {
		path: '/dashboard/',
		signedIn: true,
		answers: { '/me': { listings: [owned(1)], votes: [], staff: true } },
	},
	'staff, signed out': { path: '/staff/', signedIn: false, answers: {} },
	'staff, refused': {
		path: '/staff/',
		signedIn: true,
		answers: { '/me': { listings: [], votes: [], staff: false } },
	},
	'staff, a queue': {
		path: '/staff/',
		signedIn: true,
		answers: {
			'/me': { listings: [], votes: [], staff: true },
			'/staff/queue': { queue: [queued(1), queued(2)] },
		},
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

for (const viewport of VIEWPORTS) {
	test.describe(`Frames, ${viewport.name}`, () => {
		test.use({
			viewport: { width: viewport.width, height: viewport.height },
		});

		for (const [name, c] of Object.entries(CASES)) {
			test(`${name} lands without a shift`, async ({ page }) => {
				if (c.signedIn) await signIn(page);
				let release = () => {};
				const held = new Promise<void>((done) => (release = done));
				await page.route('**/api/v1/ballot/**', async (route) => {
					await held;
					const path = new URL(
						route.request().url(),
					).pathname.replace(/^\/api\/v1\/ballot/, '');
					const json = c.answers[path];
					await route.fulfill(
						json === undefined
							? { status: 404, json: {} }
							: { json },
					);
				});
				await watchShifts(page);
				await page.goto(c.path);
				await expect(page.locator('h1')).toBeVisible();
				await settle(page);

				release();
				await expect(page.locator('.db-skel')).toHaveCount(0);
				await settle(page);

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

test('the dashboard frame is written before any script runs', async ({
	browser,
}) => {
	const context = await browser.newContext({ javaScriptEnabled: false });
	const page = await context.newPage();
	await page.goto('/dashboard/');
	await expect(page.locator('h1')).toHaveText('Your listings');
	await expect(page.locator('.db-skel .db-item')).toHaveCount(2);
	await context.close();
});
