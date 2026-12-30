import { createCanonicalFilter } from '@kbve/astro/sitemap/canonical';
import { EXTERNAL_DOCS_ROOTS } from './external-docs.mjs';
import { isSitemapUrl } from './noindex-routes.mjs';

export function createSitemapFilter(appDir) {
	const isCanonicalUrl = createCanonicalFilter({
		appDir,
		extraRoots: EXTERNAL_DOCS_ROOTS,
	});
	return (url) => isSitemapUrl(url) && isCanonicalUrl(url);
}
