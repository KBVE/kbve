import { describe, it, expect, beforeAll } from 'vitest';
import { BASE_URL, waitForReady } from './helpers/http';

// chuckrpg.com answered with none of these while every sibling site set all
// three: the service had no transport layer at all. They come from
// jedi::transport now, so the interesting case is the static fallback --
// layering ahead of it left the whole site uncovered the first time.
describe('Security and cache headers', () => {
	beforeAll(async () => {
		await waitForReady();
	});

	it('sets the security headers on a static page', async () => {
		const res = await fetch(`${BASE_URL}/`);

		expect(res.headers.get('x-content-type-options')).toBe('nosniff');
		expect(res.headers.get('x-frame-options')).toBe('DENY');
		expect(res.headers.get('referrer-policy')).toBe(
			'strict-origin-when-cross-origin',
		);
	});

	it('sets them on the API too', async () => {
		const res = await fetch(`${BASE_URL}/health`);

		expect(res.headers.get('x-content-type-options')).toBe('nosniff');
		expect(res.headers.get('x-frame-options')).toBe('DENY');
	});

	it('caches a page for a deploy and never caches the API', async () => {
		const page = await fetch(`${BASE_URL}/`);
		expect(page.headers.get('cache-control')).toBe('public, max-age=86400');

		// Refreshed from itch on a timer; a cached copy defeats that.
		const health = await fetch(`${BASE_URL}/health`);
		expect(health.headers.get('cache-control')).toBe('no-store');
	});

	it('never caches a miss', async () => {
		const res = await fetch(`${BASE_URL}/definitely-not-a-page`);

		expect(res.status).toBe(404);
		expect(res.headers.get('cache-control')).toBe('no-store');
	});
});
