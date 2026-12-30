const KEY = 'dsh:auth:return';

/** Called as the provider redirect leaves, so the callback knows where from. */
export function rememberReturn(): void {
	try {
		sessionStorage.setItem(KEY, location.pathname + location.search);
	} catch {
		// Blocked storage costs the visitor their place, not their sign-in.
	}
}

/**
 * The page sign-in started on, or home. Only a same-origin path is honoured:
 * `//host` and `/\host` read as paths here and as another origin to the browser.
 */
export function takeReturn(): string {
	let path: string | null = null;
	try {
		path = sessionStorage.getItem(KEY);
		sessionStorage.removeItem(KEY);
	} catch {
		// As above.
	}
	if (!path || path[0] !== '/' || path[1] === '/' || path[1] === '\\') {
		return '/';
	}
	if (path.startsWith('/auth/')) return '/';
	return path;
}
