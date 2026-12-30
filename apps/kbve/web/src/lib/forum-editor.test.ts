import { describe, expect, it } from 'vitest';
import { writeError } from './forum-editor';

const res = (status: number, body: unknown) =>
	new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

describe('writeError', () => {
	it('shows a refused write as the rule it broke', async () => {
		expect(await writeError(res(400, { error: 'thread t1 is not accepting comments', refused: true }))).toBe(
			'Thread t1 is not accepting comments.',
		);
	});

	it('names the fields of an invalid payload', async () => {
		expect(await writeError(res(400, { error: 'invalid payload', fields: ['title: too short'] }))).toBe(
			'Title: too short.',
		);
	});

	it('keeps the draft in mind when the sign-in has lapsed', async () => {
		expect(await writeError(res(401, { error: 'Invalid or expired token' }))).toMatch(/draft is kept/);
		expect(await writeError(res(401, {}), false)).toBe('Your sign-in has expired. Sign in again.');
	});

	it('never shows an upstream fault verbatim', async () => {
		expect(await writeError(res(502, { error: 'upstream error' }))).toMatch(/try again/i);
		expect(await writeError(new Response('<html>', { status: 400 }))).toBe('That could not be saved (400).');
	});
});
