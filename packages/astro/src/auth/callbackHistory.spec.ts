import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthBridge } from './AuthBridge';

vi.mock('./IDBStorage', () => ({
	IDBStorage: class {
		private kept = new Map<string, string>();
		getItem = async (k: string) => this.kept.get(k) ?? null;
		setItem = async (k: string, v: string) => void this.kept.set(k, v);
		removeItem = async (k: string) => void this.kept.delete(k);
	},
}));

const JWT = ['{"alg":"HS256"}', '{"sub":"u1","exp":4102444800}', 'sig'].map(btoa).join('.');
const answers = vi.fn<typeof fetch>();

const settle = () => new Promise((r) => setTimeout(r, 50));

beforeEach(() => {
	vi.stubGlobal('fetch', answers);
	answers.mockImplementation(async () => new Response(JSON.stringify({ id: 'u1' })));
});
afterEach(() => vi.unstubAllGlobals());

describe.each([
	['herbmail', '/auth/callback', undefined],
	['the job board', '/login', '/login'],
])('a provider sign-in on %s', (_site, page, callbackPath) => {
	const arrive = () =>
		window.history.pushState(
			null,
			'',
			`${page}?next=%2Fa#access_token=${JWT}&refresh_token=r&expires_in=3600&token_type=bearer`,
		);

	it('signs in and leaves the token in no history entry', async () => {
		arrive();
		const session = await new AuthBridge('https://x.test', 'anon', callbackPath).handleCallback();
		await settle();

		expect(session?.access_token).toBe(JWT);
		expect(window.location.pathname + window.location.search).toBe(`${page}?next=%2Fa`);
		expect(window.location.href).not.toContain(JWT);
		window.history.back();
		await settle();
		expect(window.location.href).not.toContain(JWT);
	});

	it('leaves no token behind when the server refuses it', async () => {
		answers.mockImplementation(
			async () => new Response(JSON.stringify({ msg: 'bad jwt' }), { status: 403 }),
		);
		arrive();
		const session = await new AuthBridge('https://x.test', 'anon', callbackPath).handleCallback();

		expect(session).toBeNull();
		expect(window.location.href).not.toContain(JWT);
	});
});
