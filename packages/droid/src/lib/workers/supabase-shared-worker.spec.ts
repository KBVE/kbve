import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Dexie from 'dexie';
import type { SupabaseClient } from '@supabase/supabase-js';
import { SupabaseGateway } from '../gateway/SupabaseGateway';
import { WebWorkerStrategy } from '../gateway/strategies/WebWorkerStrategy';
import { SessionStorage } from '../gateway/sessionStorage';
import { getWorkerCommunication } from '../gateway/WorkerCommunication';

const stored = { access_token: 'a', refresh_token: 'r', user: { id: 'u' } };
// auth-js drops a session with no expiry.
const live = { ...stored, expires_at: Math.floor(Date.now() / 1000) + 3600 };

const real = vi.hoisted(() => ({
	use: false,
	client: null as unknown as SupabaseClient,
}));

vi.mock('@supabase/supabase-js', async (original) => {
	const actual = await original<typeof import('@supabase/supabase-js')>();
	return {
		REALTIME_POSTGRES_CHANGES_LISTEN_EVENT: {},
		createClient: (...args: Parameters<typeof actual.createClient>) =>
			real.use
				? (real.client = actual.createClient(...args))
				: {
						auth: {
							onAuthStateChange: vi.fn(),
							getSession: async () => ({
								data: { session: stored },
								error: null,
							}),
						},
					},
	};
});

const load = () => import('./supabase-shared-worker');

beforeEach(() => {
	vi.resetModules();
	vi.spyOn(console, 'log').mockImplementation(() => undefined);
	localStorage.clear();
	real.use = false;
});

afterEach(() => {
	self.onmessage = null;
	Reflect.deleteProperty(self, 'onconnect');
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('as a plain Worker', () => {
	// The script's `self` is this jsdom window, so it runs as the one worker.
	class PlainWorker {
		onmessage: ((e: { data: unknown }) => void) | null = null;
		private ready: Promise<unknown>;
		constructor() {
			vi.stubGlobal('postMessage', (data: unknown) =>
				this.onmessage?.({ data }),
			);
			this.ready = load();
		}
		postMessage(data: unknown) {
			void this.ready.then(() =>
				self.onmessage?.({ data } as MessageEvent),
			);
		}
		terminate() {}
	}

	beforeEach(() => void vi.stubGlobal('Worker', PlainWorker));

	const boot = async () => {
		const g = new SupabaseGateway({ forceStrategy: 'web-worker' });
		return { g, result: await g.init('https://ref.supabase.co', 'anon') };
	};

	it('answers, so the gateway keeps the web-worker strategy', async () => {
		const { g, result } = await boot();
		expect(result).toEqual({ session: stored });
		expect(g.getStrategyType()).toBe('web-worker');
	});

	it('finds the sign-in an older release left in localStorage', async () => {
		const raw = JSON.stringify(stored);
		localStorage.setItem('sb-ref-auth-token', raw);
		await boot();
		const db = new Dexie('sb-auth-v2');
		db.version(1).stores({ kv: 'key' });
		expect(await db.table('kv').get('sb-ref-auth-token')).toMatchObject({
			value: raw,
		});
		db.close();
	});

	it('passes on a sign-out another tab broadcasts', async () => {
		const s = new WebWorkerStrategy('ws.js', 'db.js');
		await s.init('https://ref.supabase.co', 'anon');
		const auth = vi.fn();
		s.on('auth', auth);
		const other = new BroadcastChannel('supabase_events');
		other.postMessage({
			type: 'auth',
			data: { session: null, project: 'sb-ref-auth-token' },
		});
		await vi.waitFor(() =>
			expect(auth).toHaveBeenCalledWith(
				expect.objectContaining({ session: null }),
			),
		);
		s.terminate();
		other.close();
	});

	it("ignores another project's sign-out", async () => {
		const s = new WebWorkerStrategy('ws.js', 'db.js');
		await s.init('https://ref.supabase.co', 'anon');
		const auth = vi.fn();
		s.on('auth', auth);
		const other = new BroadcastChannel('supabase_events');
		other.postMessage({
			type: 'auth',
			data: { session: null, project: 'sb-other-auth-token' },
		});
		other.postMessage({ type: 'auth', data: { session: null } });
		const later = vi.fn();
		const off = getWorkerCommunication().on('worker-error', later);
		other.postMessage({
			type: 'worker-error',
			data: {
				timestamp: Date.now(),
				worker: 'shared',
				operation: 'test',
				message: 'sent last',
			},
		});
		await vi.waitFor(() => expect(later).toHaveBeenCalled());
		off();
		expect(auth).not.toHaveBeenCalled();
		s.terminate();
		other.close();
	});

	it("passes on a sign-out by another tab's main-thread client", async () => {
		const db = new Dexie('sb-auth-v2');
		db.version(1).stores({ kv: 'key' });
		await db.table('kv').put({
			key: 'sb-ref-auth-token',
			value: JSON.stringify(live),
		});
		const s = new WebWorkerStrategy('ws.js', 'db.js');
		await s.init('https://ref.supabase.co', 'anon');
		const auth = vi.fn();
		s.on('auth', auth);

		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response(null, { status: 204 })),
		);
		const { createClient } = await vi.importActual<
			typeof import('@supabase/supabase-js')
		>('@supabase/supabase-js');
		// Built as AuthBridge builds its own.
		const bridge = createClient('https://ref.supabase.co', 'anon', {
			auth: { storage: new SessionStorage(), autoRefreshToken: false },
		});
		expect((await bridge.auth.getSession()).data.session).not.toBeNull();
		expect(auth).not.toHaveBeenCalledWith({ session: null });
		await bridge.auth.signOut();
		await vi.waitFor(() =>
			expect(auth).toHaveBeenCalledWith({ session: null }),
		);

		s.terminate();
		await bridge.auth.dispose();
		db.close();
	});

	it('keeps a first load that found no session to its own tab', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => undefined);
		const db = new Dexie('sb-auth-v2');
		db.version(1).stores({ kv: 'key' });
		const row = {
			key: 'sb-ref-auth-token',
			value: JSON.stringify(live),
		};
		await db.table('kv').put(row);

		const heard = vi.fn();
		const offHeard = getWorkerCommunication().on('auth', heard);

		real.use = true;
		const table = Object.getPrototypeOf(
			Object.getPrototypeOf(db.table('kv')),
		);
		const get = vi
			.spyOn(table, 'get')
			.mockImplementation(() => Dexie.Promise.reject(new Error('busy')));
		const ownTab = vi.fn();
		vi.stubGlobal('postMessage', ownTab);
		await load();
		const tell = (data: unknown) => self.onmessage?.({ data } as MessageEvent);
		await tell({
			id: '1',
			type: 'init',
			payload: { url: 'https://ref.supabase.co', anonKey: 'anon' },
		});
		await vi.waitFor(() =>
			expect(ownTab).toHaveBeenCalledWith({ type: 'auth', session: null }),
		);
		expect(get).toHaveBeenCalled();
		get.mockRestore();
		expect(await db.table('kv').get(row.key)).toEqual(row);

		vi.stubGlobal(
			'fetch',
			vi.fn(async () => new Response(null, { status: 204 })),
		);
		// One channel keeps its order, so a first-load null would land before this.
		const later = vi.fn();
		const off = getWorkerCommunication().on('worker-error', later);
		await tell({ id: '2', type: 'ws.send', payload: { data: 'x' } });
		await vi.waitFor(() => expect(later).toHaveBeenCalled());
		off();
		expect(heard).not.toHaveBeenCalled();

		await tell({ id: '3', type: 'signOut' });
		await vi.waitFor(() =>
			expect(heard).toHaveBeenCalledExactlyOnceWith({
				session: null,
				project: 'sb-ref-auth-token',
				instance: expect.any(String),
			}),
		);

		offHeard();
		await real.client.auth.dispose();
		db.close();
	});
});

describe('as a SharedWorker', () => {
	type Port = {
		postMessage: (msg: unknown) => void;
		onmessage?: (e: { data: unknown }) => Promise<void>;
	};

	const open = async () => {
		const close = vi.fn();
		vi.stubGlobal('close', close);
		const scope = Object.assign(self, {
			onconnect: null as ((e: { ports: Port[] }) => void) | null,
		});
		await load();
		const [a, b] = [0, 1].map(() => {
			const port: Port = { postMessage: vi.fn() };
			scope.onconnect?.({ ports: [port] });
			expect(port.postMessage).toHaveBeenCalledWith({
				type: 'ready',
				instance: expect.any(String),
			});
			return port;
		});
		return { a, b, close };
	};

	it('closes when the last tab leaves, and not before', async () => {
		const { a, b, close } = await open();
		await a.onmessage?.({ data: { type: 'leave' } });
		expect(close).not.toHaveBeenCalled();
		await b.onmessage?.({ data: { type: 'leave' } });
		expect(close).toHaveBeenCalledOnce();
	});

	const AUTO_REFRESH_TICK_MS = 30_000;
	const countTicking = () => {
		const ticking = new Set<unknown>();
		const { setInterval: every, clearInterval: stop } = globalThis;
		vi.stubGlobal('setInterval', (cb: () => void, ms: number) => {
			const id = every(cb, ms);
			if (ms === AUTO_REFRESH_TICK_MS) ticking.add(id);
			return id;
		});
		vi.stubGlobal('clearInterval', (id: ReturnType<typeof every>) => {
			ticking.delete(id);
			stop(id);
		});
		return ticking;
	};
	const initWith = (port: Port, options?: Record<string, unknown>) =>
		port.onmessage?.({
			data: {
				id: '1',
				type: 'init',
				payload: { url: 'https://ref.supabase.co', anonKey: 'anon', options },
			},
		});

	const PROBE_MS = 1_000;
	const answers = (port: Port) =>
		(port.postMessage = vi.fn((msg: unknown) => {
			if ((msg as { type?: string })?.type === 'probe')
				void port.onmessage?.({ data: { type: 'alive' } });
		}));

	it('keeps refreshing for the tabs that stay when one leaves', async () => {
		real.use = true;
		vi.stubGlobal('fetch', vi.fn(async () => Response.error()));
		const ticking = countTicking();
		const { a, b, close } = await open();
		answers(a);
		await initWith(b);
		await real.client.auth.initialize();
		expect(ticking.size).toBe(1);

		await b.onmessage?.({ data: { id: '2', type: 'leave' } });
		await new Promise((r) => setTimeout(r, PROBE_MS + 100));
		expect(close).not.toHaveBeenCalled();
		expect(ticking.size).toBe(1);
		await real.client.auth.stopAutoRefresh();
	});

	it('stops refreshing when the tabs left behind were closed, until one wakes', async () => {
		real.use = true;
		vi.stubGlobal('fetch', vi.fn(async () => Response.error()));
		const ticking = countTicking();
		const { a, b } = await open();
		await initWith(b);
		await real.client.auth.initialize();
		expect(ticking.size).toBe(1);

		await b.onmessage?.({ data: { id: '2', type: 'leave' } });
		expect(a.postMessage).toHaveBeenCalledWith({ type: 'probe' });
		await vi.waitFor(() => expect(ticking.size).toBe(0), {
			timeout: PROBE_MS + 1_000,
		});

		await a.onmessage?.({ data: { id: '3', type: 'getSession' } });
		await vi.waitFor(() => expect(ticking.size).toBe(1));
		await real.client.auth.stopAutoRefresh();
	});

	it("keeps its session store under a caller's auth options", async () => {
		real.use = true;
		vi.stubGlobal('fetch', vi.fn(async () => Response.error()));
		const db = new Dexie('sb-auth-v2');
		db.version(1).stores({ kv: 'key' });
		await db
			.table('kv')
			.put({ key: 'sb-ref-auth-token', value: JSON.stringify(live) });
		const { b } = await open();
		await initWith(b, { auth: { detectSessionInUrl: false } });
		const { data } = await real.client.auth.getSession();
		expect(data.session?.access_token).toBe('a');
		await real.client.auth.stopAutoRefresh();
		db.close();
	});
});
