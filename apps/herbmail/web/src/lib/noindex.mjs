// App surfaces sit behind sign-in and say nothing to a searcher; one list
// keeps them out of the sitemap and tags them noindex, so the two never drift.
export const NOINDEX_PREFIXES = ['/auth/', '/inbox/', '/profile/', '/dashboard/'];
export const NOINDEX_EXACT = ['/login/', '/404/'];

export function isNoindexPath(pathname) {
	if (!pathname) return false;
	const path = pathname.endsWith('/') ? pathname : `${pathname}/`;
	return NOINDEX_EXACT.includes(path) || NOINDEX_PREFIXES.some((p) => path.startsWith(p));
}

export function isIndexableUrl(url) {
	try {
		return !isNoindexPath(new URL(url).pathname);
	} catch {
		return true;
	}
}
