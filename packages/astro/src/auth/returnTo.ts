const BASE = 'https://return.invalid';

export function safePath(raw: string | null | undefined): string | null {
	if (!raw?.startsWith('/') || /[\\\p{Cc}]/u.test(raw)) return null;
	try {
		const url = new URL(raw, BASE);
		if (url.origin !== BASE) return null;
		const path = url.pathname + url.search + url.hash;
		return path.startsWith('//') ? null : path;
	} catch {
		return null;
	}
}

export interface ReturnToOptions {
	key: string;
	home: string;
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
