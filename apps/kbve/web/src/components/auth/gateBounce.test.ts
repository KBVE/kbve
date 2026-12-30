// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { aimSignInLinks, hereAsNext, loginHref, readGateRedirect, readNext } from './gateBounce';

const q = (value: string) => `?redirect_to=${encodeURIComponent(value)}`;

afterEach(() => {
	vi.restoreAllMocks();
});

describe('readGateRedirect', () => {
	it('accepts an https target on a kbve.com subdomain', () => {
		expect(
			readGateRedirect(q('https://supabase.kbve.com/project/default')),
		).toBe('https://supabase.kbve.com/project/default');
	});

	it.each([
		'argo.kbve.com',
		'windmill.kbve.com',
		'grafana.kbve.com',
		'longhorn.kbve.com',
		'forgejo.kbve.com',
		'git.kbve.com',
		'direct.git.kbve.com',
	])('accepts the gate host %s', (host) => {
		expect(readGateRedirect(q(`https://${host}/x`))).toBe(
			`https://${host}/x`,
		);
	});

	it('preserves the query on a deep-link target', () => {
		expect(
			readGateRedirect(
				q(
					'https://supabase.kbve.com/project/default/sql?schema=public',
				),
			),
		).toBe('https://supabase.kbve.com/project/default/sql?schema=public');
	});

	it('returns null when the param is absent', () => {
		expect(readGateRedirect('')).toBeNull();
		expect(readGateRedirect('?other=1')).toBeNull();
	});

	it.each([
		['plain http', 'http://supabase.kbve.com/project/default'],
		['an internal service host', 'http://studio-gate:5678/project/default'],
		['a foreign origin', 'https://evil.com/steal'],
		['a suffix lookalike', 'https://notkbve.com/steal'],
		['a prefix lookalike', 'https://kbve.com.evil.com/steal'],
		['the apex host', 'https://kbve.com/x'],
		['a kbve.com subdomain that is not a gate', 'https://chat.kbve.com/x'],
		['a gate host with a userinfo trick', 'https://argo.kbve.com@evil.com/x'],
		['another port on a gate host', 'https://argo.kbve.com:8443/x'],
		['a path-only value', '/project/default'],
		['a javascript scheme', 'javascript:alert(1)'],
		['garbage', 'not a url'],
	])('rejects %s', (_label, value) => {
		const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
		expect(readGateRedirect(q(value))).toBeNull();
		expect(warn).toHaveBeenCalledOnce();
	});

	it('warns with the rejected value so the cause is visible', () => {
		const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
		readGateRedirect(q('http://studio-gate:5678/project/default'));
		expect(warn.mock.calls[0][0]).toContain('http://studio-gate:5678');
		expect(warn.mock.calls[0][0]).toContain('not https');
	});

	it('does not warn when there is nothing to redirect to', () => {
		const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
		readGateRedirect('');
		expect(warn).not.toHaveBeenCalled();
	});
});

describe('readNext', () => {
	const n = (value: string) => `?next=${encodeURIComponent(value)}`;

	it('keeps a same-origin path with its query', () => {
		expect(readNext(n('/auth/consent?authorization_id=X'))).toBe(
			'/auth/consent?authorization_id=X',
		);
	});

	it.each([
		'//evil.com',
		'///evil.com',
		'/\\evil.com',
		'/\\/evil.com',
		'/.//evil.com',
		'/..//evil.com',
		'/a/..//evil.com',
		'/%2e%2e//evil.com',
		'/%2E//evil.com',
		'https://evil.com',
		'javascript:alert(1)',
		'evil.com',
		'/\tevil',
		'',
	])('refuses %j', (value) => {
		expect(readNext(n(value))).toBeNull();
	});

	it('ignores a redirect_to', () => {
		expect(readNext('?redirect_to=%2Fx')).toBeNull();
	});
});

describe('hereAsNext', () => {
	const at = (pathname: string, search = '', hash = '') => ({ pathname, search, hash });

	it('names the page, its query and its anchor, as readNext takes them', () => {
		const next = hereAsNext(at('/forum/t/a-thread', '?cursor=x', '#ca1-b2'))!;
		expect(next).toBe('/forum/t/a-thread?cursor=x#ca1-b2');
		expect(readNext(new URL(loginHref(next), 'https://kbve.com').search)).toBe(next);
	});

	it.each(['/', '/login/', '/login', '/register/', '/auth/callback/'])('has nothing to go back to on %s', (path) => {
		expect(hereAsNext(at(path))).toBeNull();
	});

	it('carries no token out of the hash', () => {
		expect(hereAsNext(at('/forum/', '', '#access_token=x&refresh_token=y'))).toBe('/forum/');
	});

	it('is a bare sign-in link without one', () => {
		expect(loginHref(null)).toBe('/login/');
	});
});

describe('aimSignInLinks', () => {
	let stop: AbortController;
	const press = (href: string, type = 'click') => {
		document.body.innerHTML = `<a href="${href}"><b>Sign in</b></a>`;
		const a = document.querySelector('a')!;
		a.addEventListener(type, (e) => e.preventDefault());
		a.firstElementChild!.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true }));
		return a.getAttribute('href');
	};

	beforeEach(() => {
		stop = new AbortController();
		aimSignInLinks(stop.signal);
		history.replaceState(null, '', '/dashboard/orders/?page=2');
	});
	afterEach(() => {
		stop.abort();
		history.replaceState(null, '', '/');
	});

	it.each(['/login/', '/login', '/auth/login', '/auth/login/'])('sends %s back to the page it is on', (href) => {
		const url = new URL(press(href)!, location.origin);
		expect(url.pathname).toBe(href);
		expect(readNext(url.search)).toBe('/dashboard/orders/?page=2');
	});

	it.each(['auxclick', 'contextmenu'])('does so for a new tab, on %s', (type) => {
		expect(press('/login/', type)).toContain('next=');
	});

	it.each(['/login/?next=%2Fother%2F', '/register/', '/login/help/', 'https://jobs.kbve.com/login'])(
		'leaves %s as written',
		(href) => {
			expect(press(href)).toBe(href);
		},
	);

	it('leaves the link plain on the home page', () => {
		history.replaceState(null, '', '/');
		expect(press('/login/')).toBe('/login/');
	});
});
