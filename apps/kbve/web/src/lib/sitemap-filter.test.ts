import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';
import { createSitemapFilter } from './sitemap-filter.mjs';

const appDir = fileURLToPath(new URL('../..', import.meta.url));

it('leaves out pages in docs/ that name another page as canonical', () => {
	const filter = createSitemapFilter(appDir);
	expect(filter('https://kbve.com/mc/blocks/acacia-door/')).toBe(false);
	expect(filter('https://kbve.com/mc/items/acacia-door/')).toBe(true);
	expect(filter('https://kbve.com/mc/blocks/air/')).toBe(true);
	expect(filter('https://kbve.com/dashboard/')).toBe(false);
});
