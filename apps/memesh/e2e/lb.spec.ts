import { test, expect } from '@playwright/test';

test('a meme opens at its own url and back closes it', async ({ page }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(String(e)));

	await page.setViewportSize({ width: 1280, height: 900 });
	await page.goto('/feed/');
	await page.waitForSelector('img[src*="picsum"]', { timeout: 20000 });

	const card = page.locator('button.relative.block').first();
	await card.click();
	await page.waitForTimeout(300);

	const dialog = page.locator('[aria-labelledby^="lightbox-title"]');
	await expect(dialog).toBeVisible();

	const hash = new URL(page.url()).hash;
	expect(hash).toMatch(/^#stock-/);

	// Back closes rather than leaving the feed.
	await page.goBack();
	await expect(dialog).toHaveCount(0);
	expect(new URL(page.url()).pathname).toBe('/feed/');

	// A cold load of that url opens the same meme.
	await page.goto(`/feed/${hash}`);
	await expect(page.locator('[aria-labelledby^="lightbox-title"]')).toBeVisible();

	expect(errors).toEqual([]);
});

test('every kind of media renders in the viewer', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 900 });
	await page.goto('/feed/');
	await page.waitForSelector('img[src*="picsum"]', { timeout: 20000 });

	const ids = await page.evaluate(() =>
		Array.from(document.querySelectorAll('button.relative.block')).length,
	);
	expect(ids).toBeGreaterThan(5);

	const kinds = new Set<string>();
	for (let i = 0; i < ids; i++) {
		await page.locator('button.relative.block').nth(i).click();
		const dialog = page.locator('[aria-labelledby^="lightbox-title"]');
		await expect(dialog).toBeVisible();
		let what = 'NOTHING';
		await expect
			.poll(
				async () => {
					what = await dialog.evaluate((el) => {
						if (el.querySelector('iframe')) return 'iframe';
						if (el.querySelector('video')) return 'video';
						const img = el.querySelector(
							'img[alt]:not([alt=""])',
						) as HTMLImageElement | null;
						if (!img) return 'NOTHING';
						return img.complete && img.naturalWidth > 0
							? 'img'
							: 'BROKEN';
					});
					return what;
				},
				{ timeout: 15000 },
			)
			.not.toBe('BROKEN');
		kinds.add(what);
		await page.keyboard.press('Escape');
		await expect(dialog).toHaveCount(0);
	}
	expect([...kinds].sort()).not.toContain('BROKEN');
	expect([...kinds].sort()).not.toContain('NOTHING');
	console.log('kinds seen:', [...kinds].sort().join(', '));
});

test('the viewer traps focus and the chrome is reachable', async ({ page }) => {
	await page.setViewportSize({ width: 1280, height: 900 });
	await page.goto('/feed/');
	await page.waitForSelector('img[src*="picsum"]', { timeout: 20000 });
	await page.locator('button.relative.block').first().click();
	const dialog = page.locator('[aria-labelledby^="lightbox-title"]');
	await expect(dialog).toBeVisible();

	await expect(dialog.getByLabel('Close')).toBeVisible();
	await expect(dialog.getByLabel('Copy link to this meme')).toBeVisible();

	for (let i = 0; i < 25; i++) await page.keyboard.press('Tab');
	const inside = await page.evaluate(() => {
		const d = document.querySelector('[aria-labelledby^="lightbox-title"]');
		return !!d && d.contains(document.activeElement);
	});
	expect(inside).toBe(true);
});

test('a phone link lands on the meme it names', async ({ page }) => {
	await page.setViewportSize({ width: 390, height: 844 });
	await page.goto('/feed/');
	await page.waitForSelector('[data-meme-id]', { timeout: 20000 });

	const ids = await page.$$eval('[data-meme-id]', (els) =>
		els.map((e) => e.getAttribute('data-meme-id')!),
	);
	expect(ids.length).toBeGreaterThan(3);
	const target = ids[3];

	const showing = () =>
		page.evaluate(() => {
			const mid = window.innerHeight / 2;
			for (const el of document.querySelectorAll('[data-meme-id]')) {
				const r = el.getBoundingClientRect();
				if (r.top <= mid && r.bottom >= mid) {
					return el.getAttribute('data-meme-id');
				}
			}
			return null;
		});

	// Following the link from inside the page changes the hash without
	// reloading, which is how most of these links get opened.
	await page.evaluate((id) => {
		window.location.hash = id;
	}, target);
	await expect.poll(showing, { timeout: 10000 }).toBe(target);

	// And a cold load of the same address.
	await page.goto('/');
	await page.goto(`/feed/#${target}`);
	await page.waitForSelector('[data-meme-id]', { timeout: 20000 });
	await expect.poll(showing, { timeout: 10000 }).toBe(target);

	// Swiping on re-addresses the bar, so the link you copy is what you see.
	await page.evaluate(() => {
		const card = document.querySelector('[data-meme-id]');
		const scroller = card?.parentElement as HTMLElement | null;
		scroller?.scrollBy({ top: window.innerHeight, behavior: 'instant' as ScrollBehavior });
	});
	await expect
		.poll(async () => new URL(page.url()).hash, { timeout: 10000 })
		.not.toBe(`#${target}`);

	const over = await page.evaluate(
		() => document.documentElement.scrollWidth > window.innerWidth + 1,
	);
	expect(over).toBe(false);
});
