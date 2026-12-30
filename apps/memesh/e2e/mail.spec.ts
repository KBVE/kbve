import { test, expect } from '@playwright/test';

test('the mailbox asks for a session before it asks the server for anything', async ({
	page,
}) => {
	const errors: string[] = [];
	const mailCalls: string[] = [];
	page.on('pageerror', (e) => errors.push(String(e)));
	page.on('request', (r) => {
		const path = new URL(r.url()).pathname;
		// The page is /inbox; anything under /mail is the API.
		if (path.startsWith('/mail')) mailCalls.push(path);
	});

	await page.goto('/inbox/');
	await expect(page.getByText('Sign in to read your mail')).toBeVisible({
		timeout: 20000,
	});
	// The nav carries its own sign-in pill, so scope to the mailbox's.
	const prompt = page
		.getByText('Sign in to read your mail')
		.locator('xpath=..');
	await expect(prompt.getByRole('button', { name: 'Sign In' })).toBeVisible();

	// A signed-out visit must not spend a request on a guaranteed 401.
	expect(mailCalls).toEqual([]);
	expect(errors).toEqual([]);
});

test('the mailbox page renders at phone width without sideways scroll', async ({
	page,
}) => {
	await page.setViewportSize({ width: 390, height: 844 });
	await page.goto('/inbox/');
	await expect(page.getByText('Sign in to read your mail')).toBeVisible({
		timeout: 20000,
	});
	const over = await page.evaluate(
		() => document.documentElement.scrollWidth > window.innerWidth + 1,
	);
	expect(over).toBe(false);
});
