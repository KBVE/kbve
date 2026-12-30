import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Dexie from 'dexie';
import { DirectStrategy } from './strategies/DirectStrategy';
import { SharedWorkerStrategy } from './strategies/SharedWorkerStrategy';
import { WebWorkerStrategy } from './strategies/WebWorkerStrategy';
import { mirrorSession } from './localSession';
import { SessionStorage } from './sessionStorage';
import { SupabaseGateway } from './SupabaseGateway';
import { WorkerCommunication } from './WorkerCommunication';

const SUPABASE_URL = 'https://ref.supabase.co';
const KEY = 'sb-ref-auth-token';

function session(id: string, expiresIn = 3600, refreshToken = id): string {
	const claims = btoa(JSON.stringify({ session_id: id }));
	return JSON.stringify({
		access_token: `head.${claims}.sign`,
		refresh_token: `refresh-${refreshToken}`,
		token_type: 'bearer',
		expires_in: expiresIn,
		expires_at: Math.floor(Date.now() / 1000) + expiresIn,
		user: { id },
	});
}

async function withKv<T>(fn: (kv: Dexie.Table) => Promise<T>): Promise<T> {
	const db = new Dexie('sb-auth-v2');
	db.version(1).stores({ kv: 'key' });
	try {
		return await fn(db.table('kv'));
	} finally {
		db.close();
	}
}
const idbPut = (value: string) =>
	withKv(async (kv) => kv.put({ key: KEY, value }));
const idbGet = () =>
	withKv(async (kv) => (await kv.get(KEY))?.value as string | undefined);
const idbClear = () => withKv(async (kv) => kv.clear());

const strategies: DirectStrategy[] = [];
async function signedInAs(): Promise<unknown> {
	const s = new DirectStrategy();
	strategies.push(s);
	const { user } = await s.init(SUPABASE_URL, 'anon');
	return user?.['id'] ?? null;
}

beforeEach(async () => {
	vi.spyOn(console, 'log').mockImplementation(() => undefined);
	vi.spyOn(console, 'warn').mockImplementation(() => undefined);
	vi.stubGlobal(
		'fetch',
		vi.fn(async () => {
			throw new Error('no network');
		}),
	);
	localStorage.clear();
	await idbClear();
});

afterEach(async () => {
	for (const s of strategies.splice(0)) {
		const { client } = s as unknown as {
			client: { auth: { dispose(): Promise<void> } } | null;
		};
		await client?.auth.dispose();
		s.terminate();
	}
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('DirectStrategy session store', () => {
	it('reads the sign-in AuthBridge stored in IndexedDB', async () => {
		await idbPut(session('idb'));
		expect(await signedInAs()).toBe('idb');
	});

	it('copies a localStorage session and leaves the original', async () => {
		const raw = session('local');
		localStorage.setItem(KEY, raw);
		expect(await signedInAs()).toBe('local');
		expect(await idbGet()).toBe(raw);
		expect(localStorage.getItem(KEY)).toBe(raw);
	});

	it('does not copy the same session again after a sign-out elsewhere', async () => {
		localStorage.setItem(KEY, session('local'));
		expect(await signedInAs()).toBe('local');
		await idbClear();
		expect(await signedInAs()).toBeNull();
	});

	it('copies a session made later by an older release', async () => {
		localStorage.setItem(KEY, session('local'));
		expect(await signedInAs()).toBe('local');
		await idbClear();
		localStorage.setItem(KEY, session('later', 7200));
		expect(await signedInAs()).toBe('later');
	});

	it('lets IndexedDB win, and leaves localStorage alone', async () => {
		const raw = session('local');
		await idbPut(session('idb'));
		localStorage.setItem(KEY, raw);
		expect(await signedInAs()).toBe('idb');
		expect(localStorage.getItem(KEY)).toBe(raw);
	});

	it('does not adopt a losing localStorage session after a later sign-out', async () => {
		await idbPut(session('idb'));
		localStorage.setItem(KEY, session('local'));
		expect(await signedInAs()).toBe('idb');
		await idbClear();
		expect(await signedInAs()).toBeNull();
	});

	it('ignores a localStorage row that is not a session', async () => {
		localStorage.setItem(KEY, 'not json');
		expect(await signedInAs()).toBeNull();
		expect(await idbGet()).toBeUndefined();
	});
});

describe('DirectStrategy chat socket', () => {
	it('offers the token as a subprotocol, never in the address', async () => {
		const opened: unknown[][] = [];
		vi.stubGlobal(
			'WebSocket',
			class {
				constructor(...args: unknown[]) {
					opened.push(args);
				}
				close() {}
			},
		);
		const raw = session('ws');
		await idbPut(raw);
		await signedInAs();
		await strategies[strategies.length - 1].connectWebSocket('wss://chat.test/ws');
		expect(opened).toEqual([
			['wss://chat.test/ws', ['kbve.chat', JSON.parse(raw).access_token]],
		]);
	});
});

describe('a session auth-js drops', () => {
	const refuseRefresh = () => {
		const spent: string[] = [];
		vi.stubGlobal(
			'fetch',
			vi.fn(async (_url: string, init?: RequestInit) => {
				spent.push(JSON.parse(String(init?.body)).refresh_token);
				return new Response(
					JSON.stringify({
						code: 'refresh_token_not_found',
						message: 'Invalid Refresh Token',
					}),
					{
						status: 400,
						headers: { 'content-type': 'application/json' },
					},
				);
			}),
		);
		return spent;
	};

	it('leaves a live localStorage session in place and signs in with it', async () => {
		const raw = session('local');
		const spent = refuseRefresh();
		await idbPut(session('dead', -60));
		localStorage.setItem(KEY, raw);
		expect(await signedInAs()).toBe('local');
		expect(spent).toEqual(['refresh-dead']);
		expect(localStorage.getItem(KEY)).toBe(raw);
		expect(await idbGet()).toBe(raw);
		expect(await signedInAs()).toBe('local');
	});

	it('tries a localStorage session that lost to it on an earlier visit', async () => {
		localStorage.setItem(KEY, session('local'));
		await idbPut(session('idb'));
		expect(await signedInAs()).toBe('idb');
		refuseRefresh();
		await idbPut(session('idb', -60));
		expect(await signedInAs()).toBe('local');
	});

	it('gives up once both are refused', async () => {
		const error = vi
			.spyOn(console, 'error')
			.mockImplementation(() => undefined);
		const spent = refuseRefresh();
		await idbPut(session('dead', -60));
		localStorage.setItem(KEY, session('local', -30));
		await signedInAs();
		expect(await signedInAs()).toBeNull();
		expect(spent).toEqual(['refresh-dead', 'refresh-local']);
		const refused = expect.objectContaining({
			name: 'AuthApiError',
			message: 'Invalid Refresh Token',
		});
		// auth-js prints the bare error itself, once per refused refresh.
		expect(error.mock.calls).toEqual([
			[refused],
			[refused],
			['[DirectStrategy] Session error:', refused],
		]);
		error.mockRestore();
		expect(localStorage.getItem(KEY)).toBeNull();
		expect(await idbGet()).toBeUndefined();
	});

	it('does not bring one back after a sign-out elsewhere', async () => {
		const raw = session('local');
		localStorage.setItem(KEY, raw);
		await idbPut(session('idb'));
		const store = new SessionStorage();
		await store.getItem(KEY);
		await idbClear();
		await store.removeItem(KEY);
		expect(await store.getItem(KEY)).toBeNull();
		expect(localStorage.getItem(KEY)).toBe(raw);
	});

	it('is dropped from both stores when the user signs out', async () => {
		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response(null, { status: 204 })),
		);
		await idbPut(session('idb'));
		localStorage.setItem(KEY, session('local'));
		expect(await signedInAs()).toBe('idb');
		await strategies[0].signOut();
		expect(localStorage.getItem(KEY)).toBeNull();
		expect(await signedInAs()).toBeNull();
	});
});

describe('one session in both stores', () => {
	it('keeps the later refresh when an older release moved localStorage on', async () => {
		const later = session('same', 7200, 'second');
		await idbPut(session('same', 3600, 'first'));
		localStorage.setItem(KEY, later);
		expect(await new SessionStorage().getItem(KEY)).toBe(later);
		expect(await idbGet()).toBe(later);
	});

	it('carries a worker refresh to the copy, without reviving it later', async () => {
		localStorage.setItem(KEY, session('same', 3600, 'first'));
		const next = session('same', 7200, 'second');
		mirrorSession(JSON.parse(next));
		expect(localStorage.getItem(KEY)).toBe(next);
		expect(await new SessionStorage().getItem(KEY)).toBeNull();
	});

	it('mirrors nothing over another session, a later one, or no copy', () => {
		mirrorSession(JSON.parse(session('a')));
		mirrorSession(null);
		expect(localStorage.length).toBe(0);

		const raw = session('b', 3600);
		localStorage.setItem(KEY, raw);
		mirrorSession(JSON.parse(session('a', 7200)));
		mirrorSession(JSON.parse(session('b', 1800, 'earlier')));
		expect(localStorage.getItem(KEY)).toBe(raw);
	});

	it('mirrors what the worker answers and every refresh after it', async () => {
		const at = (n: number, token: string) =>
			JSON.parse(session('same', n, token));
		vi.spyOn(SharedWorkerStrategy.prototype, 'init').mockResolvedValue({
			session: at(7200, 'second'),
		});
		vi.stubGlobal('SharedWorker', class {});
		localStorage.setItem(KEY, session('same', 3600, 'first'));
		const gateway = new SupabaseGateway({ forceStrategy: 'shared-worker' });
		await gateway.init(SUPABASE_URL, 'anon');
		expect(localStorage.getItem(KEY)).toContain('refresh-second');

		const { strategy } = gateway as unknown as {
			strategy: { onMessage(msg: unknown): void };
		};
		strategy.onMessage({ type: 'auth', session: at(10800, 'third') });
		expect(localStorage.getItem(KEY)).toContain('refresh-third');
		strategy.onMessage({ type: 'auth', session: null });
		expect(localStorage.getItem(KEY)).toContain('refresh-third');
	});

	it('brings IndexedDB up to date after refreshing while it would not open', async () => {
		await idbPut(session('same', 3600, 'first'));
		vi.spyOn(Dexie.prototype, 'open').mockImplementationOnce(() =>
			Dexie.Promise.reject(new Error('slow')),
		);
		const next = session('same', 7200, 'second');
		await new SessionStorage().setItem(KEY, next);
		await vi.waitFor(async () => expect(await idbGet()).toBe(next));
	});

	it('leaves a different IndexedDB session alone then', async () => {
		const raw = session('idb');
		await idbPut(raw);
		vi.spyOn(Dexie.prototype, 'open').mockImplementationOnce(() =>
			Dexie.Promise.reject(new Error('slow')),
		);
		const closed = vi.spyOn(Dexie.prototype, 'close');
		await new SessionStorage().setItem(KEY, session('local', 7200));
		await vi.waitFor(() => expect(closed).toHaveBeenCalledTimes(2));
		expect(await idbGet()).toBe(raw);
	});
});

describe('SessionStorage writes', () => {
	it('refreshes a localStorage copy that exists, and never makes one', async () => {
		const store = new SessionStorage();
		await store.setItem(KEY, session('a'));
		expect(localStorage.getItem(KEY)).toBeNull();

		localStorage.setItem(KEY, session('old'));
		const next = session('b');
		await store.setItem(KEY, next);
		expect(localStorage.getItem(KEY)).toBe(next);
		expect(await idbGet()).toBe(next);
	});

	it('removes both on sign-out', async () => {
		localStorage.setItem(KEY, session('local'));
		const store = new SessionStorage();
		await store.getItem(KEY);
		await store.removeItem(KEY);
		expect(localStorage.getItem(KEY)).toBeNull();
		expect(await store.getItem(KEY)).toBeNull();
	});
});

describe('blocked storage', () => {
	const blockIdb = () =>
		vi
			.spyOn(Dexie.prototype, 'open')
			.mockImplementation(() => Dexie.Promise.reject(new Error('blocked')));

	it('falls back to localStorage without IndexedDB', async () => {
		blockIdb();
		localStorage.setItem(KEY, session('local'));
		expect(await signedInAs()).toBe('local');
	});

	it('falls back when IndexedDB never opens', async () => {
		vi.spyOn(Dexie.prototype, 'open').mockImplementation(
			() => new Dexie.Promise(() => undefined),
		);
		localStorage.setItem(KEY, session('local'));
		vi.useFakeTimers();
		const read = new SessionStorage().getItem(KEY);
		await vi.advanceTimersByTimeAsync(3000);
		expect(await read).toBe(localStorage.getItem(KEY));
	});

	it('keeps the session in memory with both blocked', async () => {
		blockIdb();
		const blocked = () => {
			throw new Error('blocked');
		};
		vi.stubGlobal('localStorage', {
			getItem: blocked,
			setItem: blocked,
			removeItem: blocked,
		});
		const store = new SessionStorage();
		expect(await store.getItem(KEY)).toBeNull();
		await store.setItem(KEY, 'v');
		expect(await store.getItem(KEY)).toBe('v');
		await store.removeItem(KEY);
		expect(await store.getItem(KEY)).toBeNull();
	});
});

describe('IndexedDB failing after it opened', () => {
	let table: Dexie.Table;
	const fail = (op: 'get' | 'put') =>
		vi
			.spyOn(table, op)
			.mockImplementation(() =>
				Dexie.Promise.reject(new Error('QuotaExceededError')),
			);

	beforeEach(async () => {
		vi.spyOn(console, 'error').mockImplementation(() => undefined);
		// Each Dexie subclasses the one Table prototype.
		table = await withKv(async (kv) =>
			Object.getPrototypeOf(Object.getPrototypeOf(kv)),
		);
	});

	describe('as a web-worker page starts', () => {
		const prepare = () => {
			vi.stubGlobal('Worker', class {});
			vi.spyOn(WorkerCommunication.prototype, 'close').mockImplementation(
				() => undefined,
			);
			return {
				gateway: new SupabaseGateway({ forceStrategy: 'web-worker' }),
				worker: vi
					.spyOn(WebWorkerStrategy.prototype, 'init')
					.mockResolvedValue({ session: null }),
				direct: vi
					.spyOn(DirectStrategy.prototype, 'init')
					.mockResolvedValue({ session: null }),
			};
		};
		const start = async () => {
			const { gateway, worker, direct } = prepare();
			await gateway.init(SUPABASE_URL, 'anon');
			return { type: gateway.getStrategyType(), worker, direct };
		};

		it('stays on the main thread when IndexedDB will not open', async () => {
			vi.spyOn(Dexie.prototype, 'open').mockImplementation(() =>
				Dexie.Promise.reject(new Error('blocked')),
			);
			const { type, worker } = await start();
			expect(type).toBe('direct');
			expect(worker).not.toHaveBeenCalled();
		});

		it('stays on the main thread when IndexedDB refuses writes', async () => {
			fail('put');
			const { type, worker } = await start();
			expect(type).toBe('direct');
			expect(worker).not.toHaveBeenCalled();
		});

		it('starts nothing once terminated while reading the store', async () => {
			let release = () => undefined as void;
			vi.spyOn(table, 'get').mockImplementationOnce(
				() =>
					new Dexie.Promise((resolve) => {
						release = () => resolve(undefined);
					}),
			);
			const { gateway, worker, direct } = prepare();
			const init = gateway.init(SUPABASE_URL, 'anon');
			await vi.waitFor(() => expect(table.get).toHaveBeenCalled());
			gateway.terminate();
			release();
			await expect(init).rejects.toThrow('gateway terminated');
			expect(worker).not.toHaveBeenCalled();
			expect(direct).not.toHaveBeenCalled();
		});

		it('does not fall back once terminated while the worker starts', async () => {
			const { gateway, worker, direct } = prepare();
			let stop = (_: Error) => undefined as void;
			worker.mockImplementation(
				() => new Promise((_, reject) => void (stop = reject)),
			);
			const init = gateway.init(SUPABASE_URL, 'anon');
			await vi.waitFor(() => expect(worker).toHaveBeenCalled());
			gateway.terminate();
			stop(new Error('WebSocket worker stopped'));
			await expect(init).rejects.toThrow('WebSocket worker stopped');
			expect(direct).not.toHaveBeenCalled();
			expect(gateway.getStrategyType()).toBe('web-worker');
		});

		it('hands the worker a session it copied', async () => {
			localStorage.setItem(KEY, session('local'));
			const { type, worker, direct } = await start();
			expect(type).toBe('web-worker');
			expect(worker).toHaveBeenCalled();
			expect(direct).not.toHaveBeenCalled();
		});

		it('keeps a session it cannot copy on the main thread', async () => {
			localStorage.setItem(KEY, session('local'));
			fail('put');
			const { type, worker, direct } = await start();
			expect(type).toBe('direct');
			expect(worker).not.toHaveBeenCalled();
			expect(direct).toHaveBeenCalled();
		});

		it('falls back when reading the store never finishes', async () => {
			vi.spyOn(table, 'get').mockImplementation(
				() => new Dexie.Promise(() => undefined),
			);
			const { type, worker, direct } = await start();
			expect(type).toBe('direct');
			expect(worker).not.toHaveBeenCalled();
			expect(direct).toHaveBeenCalled();
		}, 10_000);
	});

	it('reads a localStorage session it cannot copy, and copies it later', async () => {
		const raw = session('local');
		localStorage.setItem(KEY, raw);
		const put = fail('put');
		const store = new SessionStorage();
		expect(await store.getItem(KEY)).toBe(raw);
		expect(put).toHaveBeenCalled();
		expect(await idbGet()).toBeUndefined();

		put.mockRestore();
		expect(await store.getItem(KEY)).toBe(raw);
		expect(await idbGet()).toBe(raw);
	});

	it('reads the later refresh it cannot copy', async () => {
		const later = session('same', 7200, 'second');
		await idbPut(session('same', 3600, 'first'));
		localStorage.setItem(KEY, later);
		fail('put');
		expect(await new SessionStorage().getItem(KEY)).toBe(later);
	});

	it('does not revive that refresh after a sign-out elsewhere', async () => {
		await idbPut(session('same', 3600, 'first'));
		localStorage.setItem(KEY, session('same', 7200, 'second'));
		const put = fail('put');
		const store = new SessionStorage();
		await store.getItem(KEY);
		await idbClear();
		put.mockRestore();
		expect(await store.getItem(KEY)).toBeNull();
		expect(await new SessionStorage().getItem(KEY)).toBeNull();
	});

	it('reads localStorage when the store cannot be read', async () => {
		const raw = session('local');
		localStorage.setItem(KEY, raw);
		fail('get');
		expect(await new SessionStorage().getItem(KEY)).toBe(raw);
	});

	it('does not read one already copied then', async () => {
		localStorage.setItem(KEY, session('local'));
		await new SessionStorage().getItem(KEY);
		fail('get');
		expect(await new SessionStorage().getItem(KEY)).toBeNull();
	});

	it('keeps a sign-in it cannot store, and stores it later', async () => {
		const raw = session('a');
		const put = fail('put');
		const store = new SessionStorage();
		await store.setItem(KEY, raw);
		expect(await store.getItem(KEY)).toBe(raw);

		put.mockRestore();
		expect(await new SessionStorage().getItem(KEY)).toBe(raw);
		expect(await idbGet()).toBe(raw);
	});

	it('keeps a rotated token it cannot store, and stores it later', async () => {
		const next = session('same', 7200, 'second');
		await idbPut(session('same', 3600, 'first'));
		const put = fail('put');
		await new SessionStorage().setItem(KEY, next);
		expect(await new SessionStorage().getItem(KEY)).toBe(next);

		put.mockRestore();
		expect(await new SessionStorage().getItem(KEY)).toBe(next);
		expect(await idbGet()).toBe(next);
	});

	it('does not revive that token after a sign-out elsewhere', async () => {
		await idbPut(session('same', 3600, 'first'));
		const put = fail('put');
		const store = new SessionStorage();
		await store.setItem(KEY, session('same', 7200, 'second'));
		await idbClear();
		put.mockRestore();
		expect(await store.getItem(KEY)).toBeNull();
		expect(await new SessionStorage().getItem(KEY)).toBeNull();
	});

	it('keeps a rotated token when reads fail too', async () => {
		const next = session('same', 7200, 'second');
		await idbPut(session('same', 3600, 'first'));
		const broken = [fail('get'), fail('put')];
		const store = new SessionStorage();
		await store.setItem(KEY, next);
		expect(await store.getItem(KEY)).toBe(next);

		for (const spy of broken) spy.mockRestore();
		expect(await new SessionStorage().getItem(KEY)).toBe(next);
	});

	it('rejects a write localStorage refuses too', async () => {
		fail('put');
		vi.stubGlobal('localStorage', {
			getItem: () => null,
			setItem: () => {
				throw new Error('full');
			},
			removeItem: () => undefined,
		});
		await expect(
			new SessionStorage().setItem(KEY, session('a')),
		).rejects.toThrow('QuotaExceededError');
	});

	it('rejects a sign-in that would read back as the one held', async () => {
		await idbPut(session('held'));
		fail('put');
		await expect(
			new SessionStorage().setItem(KEY, session('other', 7200)),
		).rejects.toThrow('QuotaExceededError');
		expect(localStorage.getItem(KEY)).toBeNull();
	});

	it('rejects a key that is not the session', async () => {
		fail('put');
		await expect(
			new SessionStorage().setItem(`${KEY}-code-verifier`, 'v'),
		).rejects.toThrow('QuotaExceededError');
		expect(localStorage.length).toBe(0);
	});

	it('drops a session read from localStorage once it is refused', async () => {
		localStorage.setItem(KEY, session('local'));
		fail('get');
		const store = new SessionStorage();
		await store.getItem(KEY);
		await store.removeItem(KEY).catch(() => undefined);
		expect(await store.getItem(KEY)).toBeNull();
		expect(localStorage.getItem(KEY)).toBeNull();
	});

	it('drops an unstored refresh, not only the row it replaced', async () => {
		await idbPut(session('same', 3600, 'first'));
		const put = fail('put');
		const store = new SessionStorage();
		await store.setItem(KEY, session('same', 7200, 'second'));
		await store.removeItem(KEY);
		put.mockRestore();
		expect(await new SessionStorage().getItem(KEY)).toBeNull();
		expect(localStorage.getItem(KEY)).toBeNull();
	});

	it.each(['get', 'put'] as const)(
		'stays signed out after a sign-out while %s fails',
		async (op) => {
			localStorage.setItem(KEY, session('local'));
			const broken = fail(op);
			const store = new SessionStorage();
			await store.getItem(KEY);
			await store
				.whileSigningOut(() => store.removeItem(KEY))
				.catch(() => undefined);
			expect(await store.getItem(KEY)).toBeNull();
			broken.mockRestore();
			expect(await new SessionStorage().getItem(KEY)).toBeNull();
		},
	);
});
