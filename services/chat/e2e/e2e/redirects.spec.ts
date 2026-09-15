import { test, expect } from '@playwright/test';

// This service used to serve an Astro site: a landing page, two MDX guides,
// and its own OAuth pages. The chat room moved to kbve.com/chat/ as a shared
// component and every auth page here duplicated one kbve.com already had, so
// the site is gone and the old URLs redirect. What is left on this origin is
// the API, covered by api.spec.ts and websocket.spec.ts.
//
// Nothing here follows a redirect: the targets are on another origin, and the
// point of each assertion is the status and Location the gateway produced.

const WEB = 'https://kbve.com';

test.describe('Redirects: the room', () => {
	for (const path of ['/', '/chat', '/chat/']) {
		test(`GET ${path} lands on the room, permanently`, async ({
			request,
		}) => {
			const response = await request.get(path, { maxRedirects: 0 });
			expect(response.status()).toBe(308);
			expect(response.headers()['location']).toBe(`${WEB}/chat/`);
		});
	}

	test('the query survives', async ({ request }) => {
		const response = await request.get('/chat?channel=%23general', {
			maxRedirects: 0,
		});
		expect(response.status()).toBe(308);
		expect(response.headers()['location']).toBe(
			`${WEB}/chat/?channel=%23general`,
		);
	});
});

test.describe('Redirects: the old auth pages', () => {
	// 307, not 308. A permanent redirect on an auth route is cached by the
	// browser forever, and this is exactly the kind of target worth being able
	// to repoint later.
	test('GET /auth/ keeps the path on the site', async ({ request }) => {
		const response = await request.get('/auth/', { maxRedirects: 0 });
		expect(response.status()).toBe(307);
		expect(response.headers()['location']).toBe(`${WEB}/auth/`);
	});

	test('the sub-path is carried over', async ({ request }) => {
		const response = await request.get('/auth/logout', {
			maxRedirects: 0,
		});
		expect(response.status()).toBe(307);
		expect(response.headers()['location']).toBe(`${WEB}/auth/logout`);
	});

	// An OAuth callback still in flight when this shipped lands here with its
	// code in the query. Dropping it would strand the sign-in.
	test('an in-flight callback keeps its code', async ({ request }) => {
		const response = await request.get('/auth/callback?code=abc123', {
			maxRedirects: 0,
		});
		expect(response.status()).toBe(307);
		expect(response.headers()['location']).toBe(
			`${WEB}/auth/callback?code=abc123`,
		);
	});
});

test.describe('Redirects: the old guides', () => {
	test('a guide goes to the room rather than a page that moved', async ({
		request,
	}) => {
		const response = await request.get('/guides/getting-started/', {
			maxRedirects: 0,
		});
		expect(response.status()).toBe(308);
		expect(response.headers()['location']).toBe(`${WEB}/chat/`);
	});
});

test.describe('Fallback', () => {
	test('an unknown route is JSON, not an HTML 404 page', async ({
		request,
	}) => {
		const response = await request.get('/this-route-does-not-exist');
		expect(response.status()).toBe(404);
		expect(response.headers()['content-type']).toContain(
			'application/json',
		);
		const body = await response.json();
		expect(body.error).toBe('not_found');
		expect(body.path).toBe('/this-route-does-not-exist');
	});
});

test.describe('Security headers', () => {
	test('a redirect still carries them', async ({ request }) => {
		const response = await request.get('/', { maxRedirects: 0 });
		const headers = response.headers();

		expect(headers['x-content-type-options']).toBe('nosniff');
		expect(headers['x-frame-options']).toBe('DENY');
		expect(headers['referrer-policy']).toBe(
			'strict-origin-when-cross-origin',
		);
	});
});
