import { test, expect, type Page } from '@playwright/test';

// Headless chromium has no GPU, and only falls back to software GL if told.
test.use({
	launchOptions: {
		args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
	},
});

// Two dirs on one line, so the fit puts them at a known place: the camera
// centres between them and the span takes 1/1.25 of the canvas width.
const OVERVIEW = {
	meta: {
		dirs: 2,
		files: 2,
		symbols: 2,
		dirEdges: 1,
		built_at_commit: 'e2e',
		scale: 1,
		relations: ['imports'],
	},
	dirs: [
		{ id: 'alpha', label: 'packages/alpha', x: -100, y: 0, r: 30, n: 1, files: 1, c: 0 },
		{ id: 'beta', label: 'packages/beta', x: 100, y: 0, r: 30, n: 1, files: 1, c: 1 },
	],
	dirEdges: [[0, 1, 1, 0]],
};

const PROJECTS = {
	graph: {
		nodes: {
			alpha: { name: 'alpha', type: 'library', data: { root: 'packages/alpha' } },
			beta: { name: 'beta', type: 'library', data: { root: 'packages/beta' } },
		},
		dependencies: { alpha: [{ target: 'beta' }], beta: [] },
	},
};

// The feeds come from services/graph, which a local server does not run.
async function stubFeeds(page: Page) {
	await page.route('**/graphify/overview.json', (r) =>
		r.fulfill({ json: OVERVIEW }),
	);
	await page.route('**/graphify/projects.json', (r) =>
		r.fulfill({ json: PROJECTS }),
	);
	await page.route('**/api/sitegraph.json', (r) => r.fulfill({ json: {} }));
}

test('hovering a directory names it', async ({ page }) => {
	await stubFeeds(page);
	await page.goto('/graph/');
	const canvas = page.locator('.mgx canvas');
	await expect(canvas).toBeVisible({ timeout: 60_000 });

	// Measured inside the retry: the canvas paints before it is sized, and the
	// pointer is only raycast when it moves, so one move at load can miss.
	await expect(async () => {
		const box = await canvas.boundingBox();
		if (!box) throw new Error('canvas has no box');
		const x = box.x + box.width * 0.9;
		const y = box.y + box.height / 2;
		await page.mouse.move(x - 2, y);
		await page.mouse.move(x, y);
		await expect(page.locator('.mgx__tooltip')).toContainText(
			'packages/beta',
			{ timeout: 500 },
		);
	}).toPass({ timeout: 15_000 });
});

test('selecting a list entry opens its neighbourhood', async ({ page }) => {
	await stubFeeds(page);
	await page.goto('/graph/list/');
	await page
		.locator('[data-ghub-live] button', { hasText: 'alpha' })
		.click({ timeout: 60_000 });
	await expect(page.locator('.ghub__card h2')).toHaveText('alpha');
	await expect(page.locator('[data-graph-neighborhood] svg')).toBeVisible();
	await expect(page.locator('.gnb__node--dep')).toContainText('beta');
});
