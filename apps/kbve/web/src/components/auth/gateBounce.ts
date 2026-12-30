const GATE_REDIRECT_PARAM = 'redirect_to';

// The bounce hands over an access token, so only hosts a kbve-gate actually
// serves may receive one: GATE_EXTERNAL_BASE of each gate deployment, plus the
// forgejo route's hostnames since that gate has no external base and bounces
// to whichever Host it was reached on.
const GATE_HOSTS: ReadonlySet<string> = new Set([
	'argo.kbve.com',
	'windmill.kbve.com',
	'grafana.kbve.com',
	'longhorn.kbve.com',
	'supabase.kbve.com',
	'forgejo.kbve.com',
	'git.kbve.com',
	'direct.git.kbve.com',
]);

function isTrustedGateHost(host: string): boolean {
	return GATE_HOSTS.has(host);
}

/**
 * Read a validated `redirect_to` from a URL query. Only https targets on a
 * known gate host are accepted — the value receives an access token, so an
 * unrestricted target would be an open-redirect token-exfiltration hole.
 */
export function readGateRedirect(
	search: string = typeof window !== 'undefined'
		? window.location.search
		: '',
): string | null {
	const raw = new URLSearchParams(search).get(GATE_REDIRECT_PARAM);
	if (!raw) return null;
	try {
		const url = new URL(raw);
		if (url.protocol !== 'https:') return reject(raw, 'not https');
		if (!isTrustedGateHost(url.host))
			return reject(raw, 'host is not a kbve gate');
		return url.toString();
	} catch {
		return reject(raw, 'not a parseable absolute URL');
	}
}

const NEXT_PARAM = 'next';
const NEXT_BASE = 'https://kbve.invalid';

/**
 * Read a validated `next` from a URL query: a path on this site to return to
 * after sign-in. It never receives a token, so any same-origin path will do;
 * `//host`, `/\host` and absolute URLs are refused as another site.
 */
export function readNext(
	search: string = typeof window !== 'undefined'
		? window.location.search
		: '',
): string | null {
	const raw = new URLSearchParams(search).get(NEXT_PARAM);
	if (!raw || !raw.startsWith('/') || /[\\\u0000-\u001f]/.test(raw))
		return null;
	try {
		const url = new URL(raw, NEXT_BASE);
		if (url.origin !== NEXT_BASE) return null;
		// Dot segments resolve away, so `/.//host` comes out as `//host`.
		const out = url.pathname + url.search + url.hash;
		return /^\/[\/\\]/.test(out) ? null : out;
	} catch {
		return null;
	}
}

const NOT_RETURNED_TO = /^\/(?:auth|login|register)(?:\/|$)/;

/** This page as a `next`, or null where there is no page to come back to. */
export function hereAsNext(
	at: Pick<Location, 'pathname' | 'search' | 'hash'> = window.location,
): string | null {
	if (at.pathname === '/' || NOT_RETURNED_TO.test(at.pathname)) return null;
	// An anchor only: a sign-in leaves its tokens in the hash.
	const hash = /^#[\w-]+$/.test(at.hash) ? at.hash : '';
	return at.pathname + at.search + hash;
}

export const loginHref = (next: string | null = hereAsNext()): string =>
	next ? `/login/?next=${encodeURIComponent(next)}` : '/login/';

const SIGN_IN = /^(?:\/auth)?\/login\/?$/;

/** Points every plain sign-in link, whenever drawn, back at the page it is used on. */
export function aimSignInLinks(signal?: AbortSignal): void {
	const aim = (e: Event) => {
		const a = (e.target as Element | null)?.closest?.<HTMLAnchorElement>('a[href]');
		if (!a || a.origin !== location.origin || a.search || !SIGN_IN.test(a.pathname)) return;
		const next = hereAsNext();
		if (next) a.search = `?next=${encodeURIComponent(next)}`;
	};
	// The menu and the middle button open a link without a click.
	for (const type of ['click', 'auxclick', 'contextmenu'])
		document.addEventListener(type, aim, { capture: true, signal });
}

/**
 * A rejected `redirect_to` silently drops the user on the login origin instead
 * of the gated host they asked for, which reads as a broken login rather than a
 * blocked redirect. Say so — the usual cause is a gate behind a second proxy
 * emitting an internal `http://svc:port` target, fixed with GATE_EXTERNAL_BASE.
 */
function reject(raw: string, reason: string): null {
	console.warn(
		`Ignoring untrusted ${GATE_REDIRECT_PARAM} (${reason}): ${raw}`,
	);
	return null;
}

/**
 * Hand the access token to the gate as a form post to the target URL, so no
 * URL, history entry or log holds it. The gate takes a post from this origin
 * only, sets its `kbve_gate` cookie and redirects to the same URL. Returns true
 * when it navigated.
 */
export function bounceToGate(redirectTo: string, accessToken: string): boolean {
	if (typeof window === 'undefined' || !redirectTo || !accessToken)
		return false;
	try {
		const url = new URL(redirectTo);
		if (url.protocol !== 'https:' || !isTrustedGateHost(url.host)) return false;
		url.searchParams.delete('access_token');
		const form = document.createElement('form');
		form.method = 'post';
		form.action = url.toString();
		form.hidden = true;
		const field = document.createElement('input');
		field.type = 'hidden';
		field.name = 'access_token';
		field.value = accessToken;
		form.append(field);
		document.body.append(form);
		form.submit();
		form.remove();
		return true;
	} catch {
		return false;
	}
}
