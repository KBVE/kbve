import { isNoindexOsrsPath } from './osrs-pages.mjs';

export const NOINDEX_PREFIXES = [
	'/dashboard/',
	'/auth/',
];

export const NOINDEX_EXACT = [
	'/404/',
	'/500/',
	'/502/',
	'/503/',
	'/login/',
	'/logout/',
	'/register/',
];

export function isNoindexPath(pathname) {
	if (!pathname) return false;
	const path = pathname.endsWith('/') ? pathname : `${pathname}/`;
	if (NOINDEX_EXACT.includes(path)) return true;
	return NOINDEX_PREFIXES.some((prefix) => path.startsWith(prefix));
}

// Server templates and the API live under these at build time; the services
// serve them at other paths, so they never belong in the sitemap.
export const SITEMAP_EXCLUDE_PREFIXES = ['/askama/', '/api/'];

export function isSitemapPath(pathname) {
	if (!pathname || isNoindexPath(pathname)) return false;
	const path = pathname.endsWith('/') ? pathname : `${pathname}/`;
	if (path.endsWith('_not_found/')) return false;
	if (isNoindexOsrsPath(path)) return false;
	return !SITEMAP_EXCLUDE_PREFIXES.some((prefix) => path.startsWith(prefix));
}

export function isIndexableUrl(url) {
	try {
		return !isNoindexPath(new URL(url).pathname);
	} catch {
		return true;
	}
}

export function isSitemapUrl(url) {
	try {
		return isSitemapPath(new URL(url).pathname);
	} catch {
		return true;
	}
}
