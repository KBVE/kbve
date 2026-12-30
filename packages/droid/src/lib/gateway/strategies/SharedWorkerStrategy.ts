// Strategy for desktop browsers with SharedWorker support

import type {
	ISupabaseStrategy,
	SelectOptions,
	SessionResponse,
	WebSocketStatus,
} from '../types';
import { LazyWorkerPool } from '../LazyWorkerPool';

/** Union of all possible messages arriving on the SharedWorker port. */
interface SharedWorkerEvent {
	id?: string;
	type?: string;
	ok?: boolean;
	data?: unknown;
	error?: string;
	instance?: string;
	key?: string;
	payload?: unknown;
}

/**
 * SharedWorkerStrategy: Uses SharedWorker for WebSocket + DB Worker Pool
 *
 * Architecture:
 * - SharedWorker handles WebSocket and auth (cross-tab sharing)
 * - Worker pool (3 workers) handles database operations (parallel execution)
 * - BroadcastChannel connects SharedWorker to worker pool
 *
 * Best for: Desktop Chrome, Firefox, Edge
 */
const REQUEST_TIMEOUT_MS = 20_000;

export class SharedWorkerStrategy implements ISupabaseStrategy {
	private worker?: SharedWorker;
	private port?: MessagePort;
	private workerPool?: LazyWorkerPool;
	private pending = new Map<
		string,
		{
			resolve: (value: unknown) => void;
			reject: (reason?: unknown) => void;
		}
	>();
	private listeners = new Map<string, Set<(p: unknown) => void>>();
	private sharedWorkerUrl: string | URL;
	private dbWorkerUrl: string | URL;
	private poolSize: number;
	/** Sent with every request, so a worker the browser restarted can rebuild its client. */
	private config?: {
		url: string;
		anonKey: string;
		options?: Record<string, unknown>;
	};
	private instance?: string;
	private wsIntent: { wsUrl?: string } | null = null;

	constructor(
		sharedWorkerUrl: string | URL,
		dbWorkerUrl: string | URL,
		poolSize = 3,
	) {
		this.sharedWorkerUrl = sharedWorkerUrl;
		this.dbWorkerUrl = dbWorkerUrl;
		this.poolSize = poolSize;

		if (typeof window === 'undefined') return;
		if (!('SharedWorker' in window)) {
			throw new Error('SharedWorker not supported');
		}
	}

	async init(
		url: string,
		anonKey: string,
		options?: Record<string, unknown>,
	): Promise<SessionResponse> {
		console.log('[SharedWorkerStrategy] Initializing...');
		this.config = { url, anonKey, options };

		this.worker = new SharedWorker(this.sharedWorkerUrl, {
			type: 'module',
			name: 'supabase-shared',
		});
		this.port = this.worker.port;
		this.port.onmessage = (e: MessageEvent<SharedWorkerEvent>) =>
			this.onMessage(e.data);
		this.port.start();

		this.workerPool = new LazyWorkerPool({
			size: this.poolSize,
			workerUrl: this.dbWorkerUrl,
		});
		this.workerPool.configure({ url, anonKey, options });

		const sharedWorkerInit = this.send<SessionResponse>('init', {
			url,
			anonKey,
			options,
		});

		await sharedWorkerInit;

		console.log(
			`[SharedWorkerStrategy] Initialized (SharedWorker + ${this.poolSize} DB workers, started on first use)`,
		);

		return sharedWorkerInit;
	}

	private onMessage(msg: SharedWorkerEvent) {
		if (msg?.instance) {
			const restarted = this.instance && msg.instance !== this.instance;
			this.instance = msg.instance;
			if (restarted) this.replay();
		}
		if (msg?.type === 'probe') {
			this.port?.postMessage({ type: 'alive' });
			return;
		}
		if (msg?.type === 'ready' || msg?.type === 'auth') {
			this.emit(msg.type, msg);
			return;
		}
		if (msg?.type === 'ws.message') {
			this.emit('ws.message', msg.data);
			return;
		}
		if (msg?.type === 'ws.status') {
			this.emit('ws.status', msg);
			return;
		}

		const { id, ok, data, error } = msg ?? {};
		if (id && this.pending.has(id)) {
			const pending = this.pending.get(id);
			if (!pending) return;
			const { resolve, reject } = pending;
			this.pending.delete(id);
			ok ? resolve(data) : reject(new Error(error));
		}
	}

	/** A fresh worker holds none of this tab's state; ask it for what the tab still wants. */
	private replay() {
		if (this.wsIntent) {
			this.send('ws.connect', this.wsIntent).catch(() => undefined);
		}
	}

	private send<T>(type: string, payload?: unknown): Promise<T> {
		const id = crypto.randomUUID();
		return new Promise<T>((resolve, reject) => {
			if (!this.port)
				return reject(new Error('SharedWorker unavailable'));
			const timer = setTimeout(() => {
				if (!this.pending.delete(id)) return;
				reject(new Error(`SharedWorker ${type} timed out`));
			}, REQUEST_TIMEOUT_MS);
			this.pending.set(id, {
				resolve: (value) => {
					clearTimeout(timer);
					resolve(value as T);
				},
				reject: (reason) => {
					clearTimeout(timer);
					reject(reason);
				},
			});
			this.port.postMessage({ id, type, payload, config: this.config });
		});
	}

	on(event: string, callback: (payload: unknown) => void): () => void {
		if (!this.listeners.has(event)) {
			this.listeners.set(event, new Set());
		}
		this.listeners.get(event)?.add(callback);

		return () => {
			const set = this.listeners.get(event);
			if (set) {
				set.delete(callback);
				if (set.size === 0) this.listeners.delete(event);
			}
		};
	}

	private emit(event: string, payload: unknown) {
		this.listeners.get(event)?.forEach((cb) => cb(payload));
	}

	// Auth (via SharedWorker)
	/**
	 * The DB pool is stateless, so each request carries the session's current
	 * access token; the worker uses it as the bearer (anon when signed out).
	 */
	// The pool is resolved by the caller first, so a call before init still
	// throws synchronously as it always did.
	private async withToken<T>(
		pool: LazyWorkerPool,
		send: (pool: LazyWorkerPool, token: string | null) => Promise<T>,
	): Promise<T> {
		let token: string | null = null;
		try {
			token = (await this.getSession())?.session?.access_token ?? null;
		} catch {
			// No session to read: the request goes out as anon.
		}
		return send(pool, token);
	}

	getSession(): Promise<SessionResponse> {
		return this.send<SessionResponse>('getSession');
	}

	signInWithPassword(
		email: string,
		password: string,
	): Promise<SessionResponse> {
		return this.send<SessionResponse>('signInWithPassword', {
			email,
			password,
		});
	}

	signOut(): Promise<void> {
		return this.send('signOut');
	}

	// Database (via worker pool, spawned on first call)
	private pool(): LazyWorkerPool {
		if (!this.workerPool) throw new Error('Worker pool not initialized');
		return this.workerPool;
	}

	select(table: string, opts?: SelectOptions): Promise<unknown[]> {
		return this.withToken(this.pool(), (pool, token) => pool.send('from.select', { table, ...(opts ?? {}), token }));
	}

	insert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]> {
		return this.withToken(this.pool(), (pool, token) => pool.send('from.insert', { table, data, token }));
	}

	update(
		table: string,
		data: Record<string, unknown>,
		match: Record<string, unknown>,
	): Promise<unknown[]> {
		return this.withToken(this.pool(), (pool, token) => pool.send('from.update', { table, data, match, token }));
	}

	upsert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]> {
		return this.withToken(this.pool(), (pool, token) => pool.send('from.upsert', { table, data, token }));
	}

	delete(table: string, match: Record<string, unknown>): Promise<unknown[]> {
		return this.withToken(this.pool(), (pool, token) => pool.send('from.delete', { table, match, token }));
	}

	rpc(fn: string, args?: Record<string, unknown>): Promise<unknown> {
		return this.withToken(this.pool(), (pool, token) => pool.send('rpc', { fn, args, token }));
	}

	// WebSocket (via SharedWorker)
	connectWebSocket(wsUrl?: string): Promise<WebSocketStatus> {
		this.wsIntent = { wsUrl };
		return this.send<WebSocketStatus>('ws.connect', { wsUrl });
	}

	disconnectWebSocket(): Promise<void> {
		this.wsIntent = null;
		return this.send('ws.disconnect');
	}

	sendWebSocketMessage(data: unknown): Promise<void> {
		return this.send('ws.send', { data });
	}

	getWebSocketStatus(): Promise<WebSocketStatus> {
		return this.send<WebSocketStatus>('ws.status');
	}

	onWebSocketMessage(callback: (message: unknown) => void): () => void {
		return this.on('ws.message', callback);
	}

	onWebSocketStatus(callback: (status: WebSocketStatus) => void): () => void {
		return this.on('ws.status', (payload) =>
			callback(payload as WebSocketStatus),
		);
	}

	terminate() {
		if (this.port) {
			// The page cannot stop a SharedWorker; it closes once its last tab leaves.
			this.port.onmessage = null;
			this.port.postMessage({ type: 'leave' });
			this.port = undefined;
		}
		this.workerPool?.terminate();
		this.listeners.clear();
		for (const { reject } of this.pending.values()) {
			reject(new Error('SharedWorker stopped'));
		}
		this.pending.clear();
	}
}
