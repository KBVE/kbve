import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { peekStoredSession } from './auth-peek';

type Spy = {
	storeKeys: unknown[] | null;
	dbExists: boolean;
	failOpen?: boolean;
};

function stubIndexedDB(spy: Spy) {
	const open = () => {
		const req: any = {};
		queueMicrotask(() => {
			if (spy.failOpen) return req.onerror?.();
			if (!spy.dbExists) {
				req.transaction = { abort: () => {} };
				req.onupgradeneeded?.();
				return req.onerror?.();
			}
			req.result = {
				objectStoreNames: {
					contains: () => spy.storeKeys !== null,
				},
				close: () => {},
				transaction: () => ({
					objectStore: () => ({
						getAllKeys: () => {
							const k: any = { result: spy.storeKeys };
							queueMicrotask(() => k.onsuccess?.());
							return k;
						},
					}),
				}),
			};
			req.onsuccess?.();
		});
		return req;
	};
	vi.stubGlobal('indexedDB', { open });
}

function stubWindow(search = '', hash = '', ls: Record<string, string> = {}) {
	vi.stubGlobal('window', { location: { search, hash } });
	vi.stubGlobal('localStorage', {
		get length() {
			return Object.keys(ls).length;
		},
		key: (i: number) => Object.keys(ls)[i] ?? null,
	});
}

describe('peekStoredSession', () => {
	beforeEach(() => stubWindow());
	afterEach(() => vi.unstubAllGlobals());

	it('is absent when the auth database was never created', async () => {
		stubIndexedDB({ dbExists: false, storeKeys: null });
		expect(await peekStoredSession()).toBe('absent');
	});

	it('is absent when the database holds no auth token', async () => {
		stubIndexedDB({ dbExists: true, storeKeys: ['unrelated'] });
		expect(await peekStoredSession()).toBe('absent');
	});

	it('is present when the session key is stored', async () => {
		stubIndexedDB({
			dbExists: true,
			storeKeys: ['sb-supabase-auth-token'],
		});
		expect(await peekStoredSession()).toBe('present');
	});

	it('treats a lone PKCE verifier as present so an OAuth return boots', async () => {
		stubIndexedDB({
			dbExists: true,
			storeKeys: ['sb-supabase-auth-token-code-verifier'],
		});
		expect(await peekStoredSession()).toBe('present');
	});

	it('is unknown, never absent, when IndexedDB errors', async () => {
		stubIndexedDB({ dbExists: true, storeKeys: [], failOpen: true });
		expect(await peekStoredSession()).toBe('unknown');
	});

	it('is unknown without IndexedDB', async () => {
		vi.stubGlobal('indexedDB', undefined);
		expect(await peekStoredSession()).toBe('unknown');
	});

	it('is unknown while an OAuth redirect is in the URL', async () => {
		stubWindow('?code=abc');
		stubIndexedDB({ dbExists: false, storeKeys: null });
		expect(await peekStoredSession()).toBe('unknown');
		stubWindow('', '#access_token=x');
		expect(await peekStoredSession()).toBe('unknown');
	});

	it('is present from a localStorage session without opening IndexedDB', async () => {
		stubWindow('', '', { 'sb-supabase-auth-token': '{}' });
		vi.stubGlobal('indexedDB', {
			open: () => {
				throw new Error('should not open');
			},
		});
		expect(await peekStoredSession()).toBe('present');
	});
});
