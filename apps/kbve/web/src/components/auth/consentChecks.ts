const AUTHORIZATION_ID = /^[A-Za-z0-9_-]{1,128}$/;

/** The request's `authorization_id`, or null when it is missing or not a plain token. */
export function readAuthorizationId(search: string): string | null {
	const id = new URLSearchParams(search).get('authorization_id');
	return id && AUTHORIZATION_ID.test(id) ? id : null;
}

export function authorizationUrl(base: string, id: string): string {
	return `${base}/${encodeURIComponent(id)}`;
}

// A denylist, because a native client registers a custom scheme of its own.
const REFUSED_SCHEMES: ReadonlySet<string> = new Set([
	'about:',
	'blob:',
	'data:',
	'file:',
	'filesystem:',
	'intent:',
	'javascript:',
	'vbscript:',
	'view-source:',
]);

/** Where an authorization answer may send the browser, or null when it is not a URL fit to open. */
export function clientRedirect(raw: unknown): string | null {
	if (typeof raw !== 'string') return null;
	try {
		const url = new URL(raw);
		return REFUSED_SCHEMES.has(url.protocol) ? null : url.href;
	} catch {
		return null;
	}
}
