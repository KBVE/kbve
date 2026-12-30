import {
	afterEach,
	beforeEach,
	describe,
	expect,
	it,
	onTestFinished,
	vi,
} from 'vitest';

const order = vi.hoisted((): string[] => []);

vi.mock('./strategies/DirectStrategy', () => ({
	DirectStrategy: class {
		listeners: [string, (p: unknown) => void][] = [];
		on(event: string, cb: (p: unknown) => void) {
			this.listeners.push([event, cb]);
			return () => {
				this.listeners = this.listeners.filter(([, c]) => c !== cb);
			};
		}
		onWebSocketMessage(cb: (p: unknown) => void) {
			return this.on('ws.message', cb);
		}
		onWebSocketStatus(cb: (p: unknown) => void) {
			return this.on('ws.status', cb);
		}
		emit(event: string, p: unknown) {
			for (const [e, cb] of this.listeners) if (e === event) cb(p);
		}
		init = vi.fn(async () => {
			order.push('direct init');
			this.emit('auth', { session: 'direct' });
			return { session: null };
		});
	},
}));

import { SharedWorkerStrategy } from './strategies/SharedWorkerStrategy';
import { SupabaseGateway } from './SupabaseGateway';
import { DroidEvents } from '../workers/events';

type Handler = ((e: { data: unknown }) => void) | null;

let dbWorkers: FakeDbWorker[];
let failDbWorkers = false;
let silentSharedWorker = false;
let sharedSession: { access_token: string } | null = null;
let dbMessages: { type: string; payload?: { token?: string | null } }[] = [];

class FakeDbWorker {
	onmessage: Handler = null;
	onerror: ((e: unknown) => void) | null = null;
	constructor(
		_url: unknown,
		public opts: { name: string },
	) {
		if (opts.name !== 'websocket-worker') dbWorkers.push(this);
	}
	postMessage(msg: { id: string; type: string; payload?: { token?: string | null } }) {
		if (this.opts.name === 'websocket-worker') return;
		dbMessages.push(msg);
		queueMicrotask(() =>
			this.onmessage?.({
				data: failDbWorkers
					? { id: msg.id, ok: false, error: 'db worker boom' }
					: { id: msg.id, ok: true, data: [msg.type] },
			}),
		);
	}
	terminate() {
		order.push(`terminate ${this.opts.name}`);
	}
}

class FakeSharedWorker {
	port = {
		onmessage: null as Handler,
		start() {},
		postMessage: (msg: { id: string; type: string }) => {
			if (msg.type === 'leave') order.push('leave');
			if (silentSharedWorker) return;
			queueMicrotask(() =>
				this.port.onmessage?.({
					data: { id: msg.id, ok: true, data: { session: sharedSession } },
				}),
			);
		},
	};
}

beforeEach(() => {
	dbWorkers = [];
	failDbWorkers = false;
	silentSharedWorker = false;
	sharedSession = null;
	dbMessages = [];
	order.length = 0;
	vi.stubGlobal('Worker', FakeDbWorker);
	vi.stubGlobal('SharedWorker', FakeSharedWorker);
	(window as unknown as Record<string, unknown>)['SharedWorker'] =
		FakeSharedWorker;
});

afterEach(() => {
	vi.unstubAllGlobals();
	vi.useRealTimers();
});

const make = (size = 3) => new SharedWorkerStrategy('shared.js', 'db.js', size);

describe('SharedWorkerStrategy lazy db pool', () => {
	it('init resolves without starting any db worker', async () => {
		const s = make();
		await expect(s.init('u', 'k')).resolves.toEqual({ session: null });
		expect(dbWorkers).toHaveLength(0);
	});

	it('concurrent first calls start the pool once', async () => {
		const s = make(3);
		await s.init('u', 'k');
		await Promise.all([s.select('t'), s.select('t'), s.rpc('f')]);
		expect(dbWorkers).toHaveLength(3);
		await s.select('t');
		expect(dbWorkers).toHaveLength(3);
	});

	it('each db request carries the session token, and null when signed out', async () => {
		const s = make(1);
		await s.init('u', 'k');
		await s.rpc('f');
		expect(dbMessages.find((m) => m.type === 'rpc')?.payload?.token).toBeNull();
		sharedSession = { access_token: 'jwt-1' };
		await s.rpc('f');
		await s.select('t');
		const sent = dbMessages.filter((m) => m.type === 'rpc' || m.type === 'from.select');
		expect(sent.slice(-2).map((m) => m.payload?.token)).toEqual(['jwt-1', 'jwt-1']);
	});

	it('a pool failure reaches the caller and a later call retries', async () => {
		const s = make(2);
		await s.init('u', 'k');
		failDbWorkers = true;
		await expect(s.select('t')).rejects.toThrow('db worker boom');
		failDbWorkers = false;
		await expect(s.select('t')).resolves.toBeDefined();
	});

	it('db calls before init still report an uninitialised pool', () => {
		expect(() => make().select('t')).toThrow('Worker pool not initialized');
	});
});

describe('SupabaseGateway fallback', () => {
	/** Call inside the test that stalls; the result asserts the one warning. */
	const expectStallWarning = () => {
		const warn = vi
			.spyOn(console, 'warn')
			.mockImplementation(() => undefined);
		onTestFinished(() => warn.mockRestore());
		return (from: 'shared-worker' | 'web-worker') =>
			expect(warn).toHaveBeenCalledExactlyOnceWith(
				`[SupabaseGateway] ${from} init did not complete — switching to direct strategy.`,
				new Error('worker init stalled'),
			);
	};

	it('falls back to direct when the shared worker never answers', async () => {
		const warned = expectStallWarning();
		vi.useFakeTimers();
		silentSharedWorker = true;
		const g = new SupabaseGateway({ forceStrategy: 'shared-worker' });
		const p = g.init('u', 'k');
		await vi.advanceTimersByTimeAsync(3500);
		await expect(p).resolves.toEqual({ session: null });
		expect(g.getStrategyType()).toBe('direct');
		warned('shared-worker');
		expect(dbWorkers).toHaveLength(0);
	});

	const stalled = async (
		forceStrategy: 'shared-worker' | 'web-worker',
		before: (g: SupabaseGateway) => void = () => undefined,
	) => {
		const warned = expectStallWarning();
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		silentSharedWorker = true;
		const g = new SupabaseGateway({ forceStrategy });
		before(g);
		const p = g.init('u', 'k');
		await vi.advanceTimersByTimeAsync(3500);
		await p;
		warned(forceStrategy);
		return g;
	};
	const emit = (g: SupabaseGateway, event: string, p: unknown) =>
		(
			g as unknown as {
				strategy: { emit(event: string, p: unknown): void };
			}
		).strategy.emit(event, p);

	it('tells the shared worker it left before the direct client starts', async () => {
		await stalled('shared-worker');
		expect(order).toEqual(['leave', 'direct init']);
	});

	it('stops a dedicated worker before the direct client starts', async () => {
		await stalled('web-worker');
		expect(order).toEqual(['terminate websocket-worker', 'direct init']);
	});

	it('fails the calls the abandoned worker never answered', async () => {
		const warned = expectStallWarning();
		vi.useFakeTimers();
		silentSharedWorker = true;
		const g = new SupabaseGateway({ forceStrategy: 'shared-worker' });
		const p = g.init('u', 'k');
		const session = expect(g.getSession()).rejects.toThrow('stopped');
		const rpc = expect(g.rpc('f')).rejects.toThrow('terminated');
		await vi.advanceTimersByTimeAsync(3500);
		await Promise.all([p, session, rpc]);
		warned('shared-worker');
		expect(dbWorkers).toHaveLength(0);
	});

	it('moves listeners to the direct client, in time for its first event', async () => {
		const [auth, message, status, dropped] = [
			vi.fn(),
			vi.fn(),
			vi.fn(),
			vi.fn(),
		];
		const offs: (() => void)[] = [];
		const g = await stalled('shared-worker', (g) => {
			offs.push(
				g.on('auth', auth),
				g.onWebSocketMessage(message),
				g.onWebSocketStatus(status),
			);
			g.on('auth', dropped)();
		});
		expect(auth).toHaveBeenCalledExactlyOnceWith({ session: 'direct' });
		expect(dropped).not.toHaveBeenCalled();
		emit(g, 'ws.message', 1);
		emit(g, 'ws.status', 2);
		expect(message).toHaveBeenCalledExactlyOnceWith(1);
		expect(status).toHaveBeenCalledExactlyOnceWith(2);

		for (const off of offs) off();
		emit(g, 'auth', 3);
		emit(g, 'ws.message', 3);
		emit(g, 'ws.status', 3);
		for (const cb of [auth, message, status]) {
			expect(cb).toHaveBeenCalledOnce();
		}
	});

	it('still reports worker errors from other tabs after it', async () => {
		const seen = vi.fn();
		DroidEvents.on('worker-error', seen);
		await stalled('shared-worker');
		vi.useRealTimers();
		const other = new BroadcastChannel('supabase_events');
		other.postMessage({
			type: 'worker-error',
			data: { timestamp: 1, worker: 'shared', operation: 'x', message: 'y' },
		});
		await vi.waitFor(() => expect(seen).toHaveBeenCalled());
		other.close();
	});
});
