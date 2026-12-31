import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
	describe,
	forgetReturn,
	isFrom,
	problem,
	readReturn,
	usernameOf,
} from './account.ts';

const entry = {
	email: 'a@example.test',
	password: 'long enough',
	again: 'long enough',
	username: 'healer_1',
};
const token = (claims: object) =>
	`x.${Buffer.from(JSON.stringify(claims)).toString('base64url')}.y`;

test('a complete entry passes, and signing in asks for no username', () => {
	assert.equal(problem('register', entry), null);
	assert.equal(
		problem('signin', { ...entry, username: '', again: '' }),
		null,
	);
});

test('each mistake is named', () => {
	assert.match(problem('signin', { ...entry, email: 'a@b' })!, /email/);
	assert.match(
		problem('signin', { ...entry, password: 'short' })!,
		/8 characters/,
	);
	assert.match(
		problem('register', { ...entry, username: '1st' })!,
		/Usernames/,
	);
	assert.match(
		problem('register', { ...entry, again: 'other' })!,
		/do not match/,
	);
});

test('server answers read as plain sentences', () => {
	assert.match(
		describe(new Error('Invalid login credentials')),
		/do not match/,
	);
	assert.match(describe(new TypeError('Failed to fetch')), /Could not reach/);
	assert.match(describe(null), /went wrong/);
});

test('the username comes from the token, or not at all', () => {
	assert.equal(usernameOf(token({ kbve_username: 'healer_1' })), 'healer_1');
	assert.equal(usernameOf(token({ kbve_username: '' })), null);
	assert.equal(usernameOf('not a token'), null);
});

test('the sign-in form waits for its script', () => {
	const page = readFileSync(
		new URL('../pages/login.astro', import.meta.url),
		'utf8',
	);
	const markup = page.slice(0, page.indexOf('<script>'));
	for (const form of markup.match(/<form\b[^>]*>/g)!)
		assert.match(form, /method="post"/);
	const buttons = markup.match(/<button\b[^>]*>/g)!;
	assert.equal(buttons.length, 2);
	for (const button of buttons) assert.match(button, /\bdisabled\b/);
});

test('an error in the return address is seen, in the fragment and in the query', () => {
	const error = { came: 'error' };
	assert.deepEqual(
		readReturn(
			'#error=access_denied&error_description=User+denied+access',
			'',
		),
		error,
	);
	assert.deepEqual(readReturn('', '?error=access_denied'), error);
	assert.deepEqual(readReturn('#error_code=user_banned', ''), error);
	assert.deepEqual(readReturn('', '?error_description=no'), error);
	assert.deepEqual(
		readReturn('#error=access_denied&error_code=otp_expired', ''),
		error,
	);
	assert.deepEqual(
		readReturn(
			`#access_token=${token({ sub: 'b' })}`,
			'?error=access_denied',
		),
		error,
	);
});

test('a return without an error brings a token or nothing', () => {
	assert.deepEqual(readReturn('', ''), { came: 'nothing' });
	assert.deepEqual(readReturn('#main', '?next=error'), { came: 'nothing' });
	assert.deepEqual(
		readReturn(
			`#access_token=${token({ session_id: 's2' })}&type=signup`,
			'',
		),
		{ came: 'token', sessionId: 's2' },
	);
	assert.deepEqual(readReturn('#access_token=broken', ''), {
		came: 'token',
		sessionId: null,
	});
});

test('what a return brought is gone from the address after one use', () => {
	const address = new URL(
		`https://supportdate.com/auth/callback/?access_token=${token({ session_id: 's2' })}#refresh_token=r`,
	);
	const history = {
		state: { kept: 1 },
		replaceState: (_state: unknown, _title: string, url: string) =>
			void (address.href = new URL(url, address).href),
	};
	assert.equal(readReturn(address.hash, address.search).came, 'token');
	forgetReturn({ history, location: address });
	assert.equal(address.href, 'https://supportdate.com/auth/callback/');
	assert.deepEqual(readReturn(address.hash, address.search), {
		came: 'nothing',
	});
});

test('a session from before does not pass for a sign-in that failed', () => {
	const stored = (claims: object) => ({ access_token: token(claims) });
	const back = (claims: object) =>
		readReturn(`#access_token=${token(claims)}`, '');
	const a = stored({ sub: 'a', session_id: 's1' });
	assert.equal(isFrom({ came: 'error' }, a), false);
	assert.equal(isFrom(back({ sub: 'b', session_id: 's2' }), a), false);
	assert.equal(isFrom(back({ sub: 'a', session_id: 's2' }), a), false);
	assert.equal(isFrom(back({ sub: 'a' }), a), false);
	assert.equal(isFrom(back({ sub: 'a' }), stored({ sub: 'a' })), false);
	assert.equal(isFrom({ came: 'token', sessionId: null }, a), false);
	assert.equal(isFrom(back({ sub: 'a', session_id: 's1' }), a), true);
	assert.equal(
		isFrom(
			back({ sub: 'a', session_id: 's1', exp: 1 }),
			stored({ sub: 'a', session_id: 's1', exp: 2 }),
		),
		true,
	);
	assert.equal(isFrom({ came: 'nothing' }, a), true);
});
