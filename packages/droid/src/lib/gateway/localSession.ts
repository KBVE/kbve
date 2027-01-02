const COPIED_STAMP_KEY = 'kbve:session-copied';

interface StoredSession {
	access_token: string;
	refresh_token: string;
	expires_at?: number;
	user?: { id?: string };
}

export const local = {
	get(key: string): string | null {
		try {
			return globalThis.localStorage.getItem(key);
		} catch {
			return null;
		}
	},
	set(key: string, value: string): boolean {
		try {
			globalThis.localStorage.setItem(key, value);
			return true;
		} catch {
			return false;
		}
	},
	remove(key: string) {
		try {
			globalThis.localStorage.removeItem(key);
		} catch {
		}
	},
	keys(): string[] {
		try {
			return Object.keys(globalThis.localStorage);
		} catch {
			return [];
		}
	},
};

export function sessionKey(
	url: string,
	options?: Record<string, unknown>,
): string | null {
	const auth = options?.['auth'] as { storageKey?: string } | undefined;
	if (auth?.storageKey) return auth.storageKey;
	try {
		return `sb-${new URL(url).hostname.split('.')[0]}-auth-token`;
	} catch {
		return null;
	}
}

export function parseSession(raw: string | null): StoredSession | null {
	if (!raw) return null;
	try {
		const s = JSON.parse(raw);
		return s?.access_token && s.refresh_token ? s : null;
	} catch {
		return null;
	}
}

function sessionId(s: StoredSession): string | null {
	try {
		const payload = s.access_token.split('.')[1];
		const json = atob(payload.replace(/-/g, '+').replace(/_/g, '/'));
		return JSON.parse(json).session_id ?? null;
	} catch {
		return null;
	}
}

export function isLaterRefresh(raw: string | null, than: string | null) {
	const a = parseSession(raw);
	const b = parseSession(than);
	if (!a || !b) return false;
	const id = sessionId(a);
	return (
		id !== null &&
		id === sessionId(b) &&
		(a.expires_at ?? 0) > (b.expires_at ?? 0)
	);
}

function stampOf(s: StoredSession): string {
	return `${s.user?.id}:${s.expires_at}`;
}

export const copied = {
	has(raw: string): boolean {
		const s = parseSession(raw);
		return s !== null && local.get(COPIED_STAMP_KEY) === stampOf(s);
	},
	mark(raw: string) {
		const s = parseSession(raw);
		if (s) local.set(COPIED_STAMP_KEY, stampOf(s));
	},
	forget() {
		local.remove(COPIED_STAMP_KEY);
	},
};

export function mirrorSession(session: unknown, ownKey?: string | null) {
	if (!session) return;
	const raw = JSON.stringify(session);
	for (const key of local.keys()) {
		if (key !== ownKey && !/^sb-.+-auth-token$/.test(key)) continue;
		if (isLaterRefresh(raw, local.get(key)) && local.set(key, raw)) {
			copied.mark(raw);
		}
	}
}
