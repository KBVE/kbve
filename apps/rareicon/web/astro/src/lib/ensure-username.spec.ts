import { describe, it, expect } from 'vitest';
import {
	candidateFrom,
	claimUsername,
	fallbackFor,
	usernameClaim,
	type Claimant,
} from './ensure-username';

const SUB = '0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d';

function who(over: Partial<Claimant> = {}): Claimant {
	return { sub: SUB, email: null, metadata: null, ...over };
}

function jwt(claims: Record<string, unknown>): string {
	const b64u = (o: unknown) =>
		Buffer.from(JSON.stringify(o))
			.toString('base64')
			.replace(/\+/g, '-')
			.replace(/\//g, '_')
			.replace(/=+$/, '');
	return `${b64u({ alg: 'HS256' })}.${b64u(claims)}.sig`;
}

/** A fetch that answers each call from `replies`, recording what was asked. */
function fakeFetch(replies: (readonly [number, string])[]) {
	const asked: string[] = [];
	const call = (async (_url: string, init?: RequestInit) => {
		asked.push(
			JSON.parse(String(init?.body ?? '{}')).p_username as string,
		);
		const [status, body] = replies[asked.length - 1] ?? [500, 'no reply'];
		return new Response(body, { status });
	}) as unknown as typeof fetch;
	return { call, asked };
}

const OK = [200, '{"user_id":"x","username":"y"}'] as const;
const TAKEN = [409, '{"message":"Username \\"x\\" is reserved by another user."}'] as const;
const BANNED = [400, '{"message":"Username is not allowed"}'] as const;
const HAS_ONE = [409, '{"message":"Username already set for this user"}'] as const;
const BROKEN = [503, 'upstream is down'] as const;

describe('usernameClaim', () => {
	it('reads the claim the door reads', () => {
		expect(usernameClaim(jwt({ kbve_username: 'sabin' }))).toBe('sabin');
	});

	it('is empty for a token without one, and for nonsense', () => {
		expect(usernameClaim(jwt({ sub: SUB }))).toBe('');
		expect(usernameClaim(jwt({ kbve_username: '  ' }))).toBe('');
		expect(usernameClaim('not-a-token')).toBe('');
		expect(usernameClaim('')).toBe('');
	});
});

describe('candidateFrom', () => {
	it('prefers the handle the player chose at the provider', () => {
		expect(
			candidateFrom(
				who({
					metadata: { user_name: 'Sabin_Figaro', full_name: 'Sabin' },
					email: 'sabin@kbve.com',
				}),
			),
		).toBe('sabin_figaro');
	});

	it('falls through to the display name, then the address local part', () => {
		expect(candidateFrom(who({ metadata: { name: 'Cyan Garamonde' } }))).toBe(
			'cyangaramonde',
		);
		expect(candidateFrom(who({ email: 'cyan@kbve.com' }))).toBe('cyan');
	});

	it('never yields a whole address', () => {
		expect(candidateFrom(who({ email: 'cyan@kbve.com' }))).not.toContain('@');
	});

	it('skips a handle that sanitises to something the table refuses', () => {
		// Two characters left after stripping, and a reserved prefix.
		expect(candidateFrom(who({ metadata: { user_name: '☃☃x!' } }))).toBe(
			fallbackFor(SUB),
		);
		expect(candidateFrom(who({ metadata: { user_name: 'xn--abc' } }))).toBe(
			fallbackFor(SUB),
		);
	});

	it('produces something the username rules accept', () => {
		for (const candidate of [
			candidateFrom(who({ metadata: { user_name: '--Sabin--' } })),
			candidateFrom(who()),
			fallbackFor('nothing-hex-here'),
		]) {
			expect(candidate).toMatch(/^[a-z0-9_-]{3,63}$/);
		}
	});
});

describe('claimUsername', () => {
	it('claims the first candidate when it is free', async () => {
		const { call, asked } = fakeFetch([OK]);
		await expect(
			claimUsername('token', who({ metadata: { user_name: 'sabin' } }), {
				fetchImpl: call,
			}),
		).resolves.toBe(true);
		expect(asked).toEqual(['sabin']);
	});

	it('suffixes a taken name rather than giving up', async () => {
		const { call, asked } = fakeFetch([TAKEN, OK]);
		await expect(
			claimUsername('token', who({ metadata: { user_name: 'sabin' } }), {
				fetchImpl: call,
			}),
		).resolves.toBe(true);
		expect(asked[0]).toBe('sabin');
		expect(asked[1]).toMatch(/^sabin-[0-9a-f]{4}$/);
	});

	it('drops a banned seed instead of suffixing it', async () => {
		const { call, asked } = fakeFetch([BANNED, OK]);
		await expect(
			claimUsername('token', who({ metadata: { user_name: 'admin' } }), {
				fetchImpl: call,
			}),
		).resolves.toBe(true);
		expect(asked[0]).toBe('admin');
		expect(asked[1]).toMatch(/^player-[0-9a-f]{6}-[0-9a-f]{4}$/);
	});

	it('treats an account that already has one as done', async () => {
		const { call, asked } = fakeFetch([HAS_ONE]);
		await expect(
			claimUsername('token', who({ metadata: { user_name: 'sabin' } }), {
				fetchImpl: call,
			}),
		).resolves.toBe(true);
		expect(asked).toHaveLength(1);
	});

	it('stops at an error it cannot read, rather than retrying blind', async () => {
		const { call, asked } = fakeFetch([BROKEN]);
		await expect(
			claimUsername('token', who(), { fetchImpl: call }),
		).resolves.toBe(false);
		expect(asked).toHaveLength(1);
	});

	it('gives up after a bounded number of collisions', async () => {
		const { call, asked } = fakeFetch([TAKEN, TAKEN, TAKEN, TAKEN, TAKEN]);
		await expect(
			claimUsername('token', who(), { fetchImpl: call }),
		).resolves.toBe(false);
		expect(asked).toHaveLength(5);
	});

	it('survives a fetch that throws', async () => {
		const call = (async () => {
			throw new Error('offline');
		}) as unknown as typeof fetch;
		await expect(
			claimUsername('token', who(), { fetchImpl: call }),
		).resolves.toBe(false);
	});
});
