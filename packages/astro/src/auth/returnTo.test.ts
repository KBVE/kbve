import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createReturnTo, safePath } from './returnTo';

const KEY = 'test-next';
const returnTo = createReturnTo({ key: KEY, home: '/inbox/' });

beforeEach(() => sessionStorage.clear());
afterEach(() => vi.unstubAllGlobals());

const offSite = [
	null,
	undefined,
	'',
	'evil.com',
	'https://evil.com',
	'javascript:alert(1)',
	'//evil.com',
	'///evil.com',
	'/\\evil.com',
	'/\\/evil.com',
	'/a\\b',
	'/\t/evil.com',
	'/\n/evil.com',
	'/\r/evil.com',
	'\t//evil.com',
	'/a\u0000',
	'/a\u007f',
	'/a\u0085',
	'/.//evil.com',
	'/..//evil.com',
	'/a/..//evil.com',
	'/%2e%2e//evil.com',
];

describe('safePath', () => {
	it.each(offSite)('refuses %j', (path) => {
		expect(safePath(path)).toBeNull();
	});

	it.each(['%2F%09%2Fevil.com', '%2F%0A%2Fevil.com', '%2F%5Cevil.com'])(
		'refuses %s as a query value',
		(value) => {
			const next = new URLSearchParams(`next=${value}`).get('next');
			expect(safePath(next)).toBeNull();
		},
	);

	it.each([
		'/',
		'/inbox/',
		'/inbox/?box=sent&q=a%20b#m-12',
		'/inbox/?to=https://evil.com',
		'/a//b',
		'/a/%09/b',
	])('keeps %s', (path) => {
		expect(safePath(path)).toBe(path);
	});

	it('resolves dot segments', () => {
		expect(safePath('/a/../inbox/?x=1')).toBe('/inbox/?x=1');
	});
});

describe('createReturnTo', () => {
	it.each([
		'/login',
		'/login/',
		'/login?next=%2Finbox%2F',
		'/login#x',
		'/auth',
		'/auth/logout',
		'/./login',
		'/inbox/../auth/callback',
	])('refuses to return to %s', (path) => {
		expect(returnTo.safe(path)).toBeNull();
	});

	it.each(['/login-help', '/authors/', '/guides/login/'])(
		'keeps %s',
		(path) => {
			expect(returnTo.safe(path)).toBe(path);
		},
	);

	it('takes its own deny list', () => {
		const own = createReturnTo({ key: KEY, home: '/', deny: ['/signin'] });
		expect(own.safe('/signin/x')).toBeNull();
		expect(own.safe('/login')).toBe('/login');
	});

	it('gives a held path back once', () => {
		returnTo.hold('/inbox/?box=sent#m-12');
		expect(returnTo.take()).toBe('/inbox/?box=sent#m-12');
		expect(returnTo.take()).toBe('/inbox/');
	});

	it('forgets the held path when given one it refuses', () => {
		returnTo.hold('/profile/');
		returnTo.hold('//evil.com');
		expect(sessionStorage.getItem(KEY)).toBeNull();
	});

	it.each(['//evil.com', '/\t/evil.com', '/auth/logout'])(
		'lands home on a stored %j',
		(value) => {
			sessionStorage.setItem(KEY, value);
			expect(returnTo.take()).toBe('/inbox/');
			expect(sessionStorage.getItem(KEY)).toBeNull();
		},
	);

	it('lands home when storage is blocked', () => {
		const blocked = () => {
			throw new DOMException('denied', 'SecurityError');
		};
		vi.stubGlobal('sessionStorage', {
			getItem: blocked,
			setItem: blocked,
			removeItem: blocked,
		});
		expect(() => returnTo.hold('/profile/')).not.toThrow();
		expect(returnTo.take()).toBe('/inbox/');
	});
});
