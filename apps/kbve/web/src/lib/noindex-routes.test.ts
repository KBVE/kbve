import { describe, expect, it } from 'vitest';
import { isNoindexPath, isSitemapPath, isSitemapUrl } from './noindex-routes.mjs';

describe('sitemap paths', () => {
	it('leaves out server templates, the API and not-found shells', () => {
		for (const p of [
			'/askama/profile/',
			'/askama/forum/thread/',
			'/api/',
			'/api/proto/',
			'/askama/profile_not_found/',
			'/osrs_not_found/',
			'/dashboard/account/',
		])
			expect(isSitemapPath(p), p).toBe(false);
		expect(isSitemapUrl('https://kbve.com/askama/profile/')).toBe(false);
	});

	it('keeps ordinary pages', () => {
		for (const p of ['/', '/forum/', '/osrs/', '/legal/', '/api-docs/'])
			expect(isSitemapPath(p), p).toBe(true);
	});

	it('never marks a template noindex, since live pages are built from it', () => {
		expect(isNoindexPath('/askama/profile/')).toBe(false);
		expect(isNoindexPath('/askama/forum/thread/')).toBe(false);
	});
});
