const BASE = 'https://return.invalid';

/** A path on this site, normalised, or null for anything a browser could read as another site. */
export function safePath(raw: string | null | undefined): string | null {
	// Browsers drop tabs and newlines and read `\` as `/`, so either can hide a `//host`.
	if (!raw?.startsWith('/') || /[\\\p{Cc}]/u.test(raw)) return null;
	try {
		const url = new URL(raw, BASE);
		if (url.origin !== BASE) return null;
		// Dot segments resolve away, so `/.//host` comes out as `//host`.
		const path = url.pathname + url.search + url.hash;
		return path.startsWith('//') ? null : path;
	} catch {
		return null;
	}
}

export interface ReturnToOptions {
	/** The sessionStorage key. */
	key: string;
	/** Where `take` lands when nothing usable was held. */
	home: string;
	/** Paths never returned to, with everything under them. */
	deny?: readonly string[];
}

export interface ReturnTo {
	safe(path: string | null | undefined): string | null;
	hold(path: string | null | undefined): void;
	take(): string;
}

export function createReturnTo({
	key,
	home,
	deny = ['/auth', '/login'],
}: ReturnToOptions): ReturnTo {
	const safe: ReturnTo['safe'] = (path) => {
		const to = safePath(path);
		if (!to) return null;
		const { pathname } = new URL(to, BASE);
		const denied = deny.some(
			(d) => pathname === d || pathname.startsWith(`${d}/`),
		);
		return denied ? null : to;
	};
	return {
		safe,
		hold(path) {
			try {
				const to = safe(path);
				if (to) sessionStorage.setItem(key, to);
				else sessionStorage.removeItem(key);
			} catch {
				// storage blocked; sign-in lands on home
			}
		},
		take() {
			try {
				const to = safe(sessionStorage.getItem(key));
				sessionStorage.removeItem(key);
				return to ?? home;
			} catch {
				return home;
			}
		},
	};
}
