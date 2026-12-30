import { test, expect, type Page } from '@playwright/test';

// Later hybrid-island work adds its routes here. Signed-out is what these
// pages are measured as, but for the contract below.
const ROUTES = [
	'/',
	'/login/',
	'/webmaster/',
	'/graph/list/',
	'/dashboard/',
	'/osrs/3rd-age-amulet/',
	'/mc/items/acacia-boat/',
	'/market/contracts/view/?id=0193a7a4-0000-7000-8000-000000000001',
];

const BUDGET = 0.01;

// The dashboard home reads this feed on load, and a live fetch would make the
// cards that paint from it vary run to run.
const STUBS: Record<string, { route: string; json: unknown }> = {
	'/dashboard/': {
		route: '**/graphify/projects.json',
		json: {
			graph: {
				nodes: { a: { type: 'library' }, b: { type: 'application' } },
			},
		},
	},
};

declare global {
	interface Window {
		__cls: number;
	}
}

// Registered before any page script so shifts during first paint count;
// buffered covers entries the browser queued before the observer existed.
async function watchShifts(page: Page): Promise<void> {
	await page.addInitScript(() => {
		window.__cls = 0;
		new PerformanceObserver((list) => {
			for (const entry of list.getEntries()) {
				const shift = entry as PerformanceEntry & {
					value: number;
					hadRecentInput: boolean;
				};
				if (!shift.hadRecentInput) window.__cls += shift.value;
			}
		}).observe({ type: 'layout-shift', buffered: true });
	});
}

for (const route of ROUTES) {
	test(`layout shift stays under budget on ${route}`, async ({ page }) => {
		await watchShifts(page);

		const stub = STUBS[route];
		if (stub) {
			await page.route(stub.route, (r) =>
				r.fulfill({ json: stub.json }),
			);
		}

		await page.goto(route, { waitUntil: 'load' });
		// Islands hydrate and fetch after load; a page that never goes idle
		// (polling, streams) is measured at the timeout rather than failed.
		await page
			.waitForLoadState('networkidle', { timeout: 10_000 })
			.catch(() => {});
		await page.waitForTimeout(1_000);

		const cls = await page.evaluate(() => window.__cls);
		expect(cls, `CLS on ${route}`).toBeLessThan(BUDGET);
	});
}

const POSTER = '11111111-1111-4111-8111-111111111111';
const TAKER = '22222222-2222-4222-8222-222222222222';
const ARBITER = '33333333-3333-4333-8333-333333333333';
const CONTRACT = '0193a7a4-0000-7000-8000-000000000001';
const at = (hour: number) => `2026-12-16T${String(hour).padStart(2, '0')}:00:00Z`;

const event = (
	event_id: number,
	kind: string,
	actor_id: string,
	actor_role: string,
	more: object = {},
) => ({
	event_id,
	kind,
	actor_id,
	actor_role,
	terms_version: 1,
	at: at(event_id),
	...more,
});

const DETAIL = {
	contract: {
		contract_id: CONTRACT,
		poster_id: POSTER,
		taker_id: TAKER,
		arbiter_id: ARBITER,
		currency: 'credits',
		total: 5_000_000,
		arbiter_fee: 500_000,
		status: 'active',
		terms_version: 1,
		escalated: false,
		poster_accepted_at: at(1),
		taker_accepted_at: at(2),
		arbiter_accepted_at: at(3),
		activated_at: at(3),
		created_at: at(1),
		updated_at: at(5),
		milestones: [
			{ seq: 1, title: 'Design', amount: 2_000_000, status: 'released', submitted_at: at(4), settled_at: at(5) },
			{ seq: 2, title: 'Build', amount: 2_000_000, status: 'submitted', submitted_at: at(6) },
			{ seq: 3, title: 'Handover', amount: 1_000_000, status: 'open' },
		],
	},
	events: [
		event(1, 'proposed', POSTER, 'poster'),
		event(2, 'accepted', TAKER, 'taker'),
		event(3, 'accepted', ARBITER, 'arbiter'),
		event(4, 'activated', ARBITER, 'arbiter', { ledger_id: 41 }),
		event(5, 'milestone_submitted', TAKER, 'taker', { milestone_seq: 1 }),
		event(6, 'milestone_released', POSTER, 'poster', { milestone_seq: 1, ledger_id: 44 }),
	],
};

test('layout shift stays under budget on a signed-out contract, phone', async ({
	page,
}) => {
	await page.setViewportSize({ width: 390, height: 844 });
	await watchShifts(page);
	await page.goto(`/market/contracts/view/?id=${CONTRACT}`, {
		waitUntil: 'load',
	});
	await expect(
		page.locator('[data-ct-view="unauthenticated"]'),
	).toBeVisible();
	await page.waitForTimeout(1_000);
	const cls = await page.evaluate(() => window.__cls);
	expect(cls, 'CLS on a contract').toBeLessThan(BUDGET);
});

for (const [size, viewport] of [
	['desktop', { width: 1280, height: 720 }],
	['a tall desktop', { width: 1920, height: 1080 }],
	['phone', { width: 390, height: 844 }],
] as const) {
	test(`layout shift stays under budget on a signed-in contract, ${size}`, async ({
		page,
		baseURL,
	}) => {
		await page.setViewportSize(viewport);
		await watchShifts(page);
		await page.addInitScript((id) => {
			// With no workers supabase-js runs in the page and reads the session below; no sign-in call is made.
			Reflect.deleteProperty(window, 'SharedWorker');
			Reflect.deleteProperty(window, 'Worker');
			const exp = Math.floor(Date.now() / 1000) + 86_400;
			const part = (o: unknown) =>
				btoa(JSON.stringify(o)).replace(/=+$/, '');
			localStorage.setItem(
				'sb-supabase-auth-token',
				JSON.stringify({
					access_token: `${part({ alg: 'none' })}.${part({ sub: id, exp })}.e2e`,
					refresh_token: 'e2e',
					token_type: 'bearer',
					expires_in: 86_400,
					expires_at: exp,
					user: { id, email: 'poster@example.test' },
				}),
			);
			localStorage.setItem('sb-auth-migrated', 'true');
			// What a returning visitor holds: Head.astro reads it before first paint.
			localStorage.setItem(
				'cache:profile:me',
				JSON.stringify({ user_id: id, cached_at: Date.now(), profile: { username: 'poster' } }),
			);
		}, POSTER);
		// Nothing off this server is asked, so the made-up session goes nowhere.
		await page.route('**/*', (r) =>
			new URL(r.request().url()).origin === new URL(baseURL!).origin
				? r.continue()
				: r.abort(),
		);
		await page.route('**/api/v1/**', (r) => r.fulfill({ status: 404, json: {} }));
		await page.route(`**/api/v1/contracts/${CONTRACT}`, (r) =>
			r.fulfill({ json: DETAIL }),
		);

		await page.goto(`/market/contracts/view/?id=${CONTRACT}`, {
			waitUntil: 'load',
		});
		await expect(page.locator('[data-ct-view="ready"]')).toBeVisible();
		await expect(page.locator('[data-ct-events] li')).toHaveCount(6);
		await page.waitForTimeout(1_000);

		const cls = await page.evaluate(() => window.__cls);
		expect(cls, 'CLS on a contract').toBeLessThan(BUDGET);
	});
}

const GIG = {
	id: '0193a7a4-0000-7000-8000-000000000002',
	title: 'Pixel-art character set for a roguelite',
	summary: '12 animated heroes and enemies at 32×32 on one cohesive palette.',
	budget_type: 2,
	budget_min: 320_000,
	budget_max: 600_000,
	currency: 'USD',
	location_pref: 0,
	poster: { handle: 'studio', org_name: 'A Studio' },
};

for (const [size, viewport] of [
	['desktop', { width: 1280, height: 720 }],
	['a tall desktop', { width: 1920, height: 1080 }],
	['phone', { width: 390, height: 844 }],
] as const) {
	for (const count of [0, 6]) {
		test(`layout shift stays under budget on the market with ${count} gigs, ${size}`, async ({
			page,
		}) => {
			await page.setViewportSize(viewport);
			await watchShifts(page);
			await page.route('**/api/v1/market/listings*', (r) =>
				r.fulfill({ json: [] }),
			);
			await page.route('https://jobs.kbve.com/api/gigs*', (r) =>
				r.fulfill({
					headers: { 'access-control-allow-origin': '*' },
					json: { gigs: Array(count).fill(GIG), next_cursor: null },
				}),
			);
			await page.goto('/market/', { waitUntil: 'load' });
			if (count) await expect(page.locator('[data-gigs-list] li')).toHaveCount(count);
			else await expect(page.locator('[data-gigs-text]')).toContainText('No open gigs');
			await expect(page.locator('[data-mkt-empty]')).toBeVisible();
			await page.waitForTimeout(1_000);
			const cls = await page.evaluate(() => window.__cls);
			expect(cls, 'CLS on the market').toBeLessThan(BUDGET);
			const [row, frame] = await page.evaluate(() => {
				const gigs = document.querySelector('.mkt-gigs')!;
				return [gigs, gigs.closest('.bento-frame')!].map(
					(el) => el.getBoundingClientRect().width,
				);
			});
			expect(row, 'the gigs scroll inside the frame').toBeLessThanOrEqual(frame);
		});
	}
}
