import { describe, expect, it } from 'vitest';
import {
	authorizationUrl,
	clientRedirect,
	readAuthorizationId,
} from './consentChecks';

describe('readAuthorizationId', () => {
	const q = (value: string) =>
		`?authorization_id=${encodeURIComponent(value)}`;

	it.each([
		'X',
		'k3jq7w2mzt5p9xv4c8hn6rbd1fgs0yla',
		'3f2b8c1e-7a44-4d0e-9b52-6f1d2c3e4a5b',
		'abc_DEF-123',
	])('keeps %s', (id) => {
		expect(readAuthorizationId(q(id))).toBe(id);
	});

	it.each([
		'',
		'.',
		'..',
		'../../admin/users',
		'a/b',
		'a\\b',
		'a?b',
		'a#b',
		'a%2fb',
		'a b',
		'a\n',
		'é',
		'a'.repeat(129),
	])('refuses %j', (id) => {
		expect(readAuthorizationId(q(id))).toBeNull();
	});

	it('is null without the parameter', () => {
		expect(readAuthorizationId('')).toBeNull();
		expect(readAuthorizationId('?id=X')).toBeNull();
	});
});

describe('authorizationUrl', () => {
	it('keeps the id to one path segment', () => {
		expect(authorizationUrl('https://a.test/oauth', 'X')).toBe(
			'https://a.test/oauth/X',
		);
		expect(authorizationUrl('https://a.test/oauth', '../x?y')).toBe(
			'https://a.test/oauth/..%2Fx%3Fy',
		);
	});
});

describe('clientRedirect', () => {
	it.each([
		'https://git.kbve.com/user/oauth2/kbve/callback?code=a&state=b',
		'http://127.0.0.1:8123/callback?code=a',
		'http://localhost:3000/callback#x',
		'kbve://auth/callback?code=a',
		'kbve-desktop://auth/callback?code=a',
		'chuckrpg-launcher://auth/callback?code=a',
		'com.example.app:/oauth?code=a',
	])('keeps %s', (url) => {
		expect(clientRedirect(url)).toBe(url);
	});

	it.each([
		'javascript:void 0',
		'JavaScript:void 0',
		' javascript:void 0',
		'java\tscript:void 0',
		'\u0001javascript:void 0',
		'data:text/html,x',
		'blob:https://kbve.com/x',
		'vbscript:x',
		'file:///etc/hosts',
		'filesystem:https://kbve.com/x',
		'about:blank',
		'view-source:https://kbve.com',
		'intent://x#Intent;end',
	])('refuses %j', (url) => {
		expect(clientRedirect(url)).toBeNull();
	});

	it.each(['', '/path', '//evil.com', 'evil.com', null, undefined, 7, {}])(
		'refuses %j, which is not an absolute URL',
		(value) => {
			expect(clientRedirect(value)).toBeNull();
		},
	);
});
