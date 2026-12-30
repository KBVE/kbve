import { test, expect } from '@playwright/test';

const LOG = 'e2e:view-transition';

// Pages with no rail: the first render lands right as the stylesheets do.
for (const target of ['/graph/', '/chat/', '/api/']) {
	test(`navigating to ${target} runs its view transition`, async ({
		page,
	}) => {
		// Routing turns the HTTP cache off, so every stylesheet arrives cold.
		await page.route('**/*', (route) => route.continue());
		await page.addInitScript((key) => {
			if (window.top !== window) return;
			const note = (line: string) => {
				const seen = JSON.parse(sessionStorage.getItem(key) ?? '[]');
				seen.push(`${location.pathname} ${line}`);
				sessionStorage.setItem(key, JSON.stringify(seen));
			};
			addEventListener('pagereveal', (e) =>
				note(e.viewTransition ? 'transition' : 'none'),
			);
			addEventListener('unhandledrejection', (e) =>
				note(String(e.reason)),
			);
		}, LOG);

		await page.goto('/auth/');
		await page.evaluate((href) => location.assign(href), target);
		await page.waitForURL(`**${target}`);
		await page.waitForTimeout(1000);

		const seen: string[] = await page.evaluate(
			(key) => JSON.parse(sessionStorage.getItem(key) ?? '[]'),
			LOG,
		);
		expect(seen.filter((line) => line.startsWith(target))).toEqual([
			`${target} transition`,
		]);
	});
}
