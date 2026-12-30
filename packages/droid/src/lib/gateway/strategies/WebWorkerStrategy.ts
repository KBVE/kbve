// Strategy for browsers without SharedWorker (Android, Safari)

import type {
	BroadcastEvent,
	ISupabaseStrategy,
	SelectOptions,
	SessionResponse,
	WebSocketStatus,
} from '../types';
import { LazyWorkerPool } from '../LazyWorkerPool';
import { getWorkerCommunication } from '../WorkerCommunication';
import { sessionKey } from '../localSession';

/**
 * WebWorkerStrategy: Uses dedicated WebSocket worker + DB Worker Pool
 *
 * Architecture:
 * - Dedicated WebSocket worker handles WebSocket and auth (no cross-tab)
 * - Worker pool (3 workers) handles database operations (parallel execution)
 * - BroadcastChannel connects WebSocket worker to worker pool
 *
 * Best for: Android, Safari, browsers without SharedWorker
 */
export class WebWorkerStrategy implements ISupabaseStrategy {
	private wsWorker?: Worker;
	private workerPool?: LazyWorkerPool;
	private pending = new Map<
		string,
		{
			resolve: (value: unknown) => void;
			reject: (reason?: unknown) => void;
		}
	>();
	private listeners = new Map<string, Set<(p: unknown) => void>>();
	private offAuth?: () => void;
	private authJs?: BroadcastChannel;
	private instance?: string;
	private wsWorkerUrl: string | URL;
	private dbWorkerUrl: string | URL;
	private poolSize: number;

	constructor(
		wsWorkerUrl: string | URL,
		dbWorkerUrl: string | URL,
		poolSize = 3,
	) {
		this.wsWorkerUrl = wsWorkerUrl;
		this.dbWorkerUrl = dbWorkerUrl;
		this.poolSize = poolSize;

		if (typeof window === 'undefined') return;
		if (!('Worker' in window)) {
			throw new Error('Worker not supported');
		}
	}

	async init(
		url: string,
		anonKey: string,
		options?: Record<string, unknown>,
	): Promise<SessionResponse> {
		console.log('[WebWorkerStrategy] Initializing...');

		this.wsWorker = new Worker(this.wsWorkerUrl, {
			type: 'module',
			name: 'websocket-worker',
		});
		this.wsWorker.onmessage = (e) => this.onMessage(e.data);
		this.wsWorker.onerror = (err) =>
			console.error('[WebWorkerStrategy] WebSocket worker error:', err);

		// Another tab's sign-in or sign-out, which this tab's own worker never hears of.
		const project = sessionKey(url, options);
		this.offAuth = getWorkerCommunication().on('auth', (payload) => {
			const heard = payload as { project?: unknown; instance?: unknown };
			if (heard?.project !== project) return;
			// Its own worker's changes arrive by postMessage.
			if (heard.instance && heard.instance === this.instance) return;
			this.emit('auth', payload);
		});
		this.listenToAuthJs(project);

		this.workerPool = new LazyWorkerPool({
			size: this.poolSize,
			workerUrl: this.dbWorkerUrl,
		});
		this.workerPool.configure({ url, anonKey, options });

		const wsWorkerInit = this.send<SessionResponse>('init', {
			url,
			anonKey,
			options,
		});

		await wsWorkerInit;

		console.log(
			`[WebWorkerStrategy] Initialized (WebSocket worker + ${this.poolSize} DB workers, started on first use)`,
		);

		return wsWorkerInit;
	}

	/** AuthBridge's client tells other tabs on auth-js's channel, absent in a worker. */
	private listenToAuthJs(key: string | null) {
		if (!key || typeof BroadcastChannel === 'undefined') return;
		this.authJs = new BroadcastChannel(key);
		this.authJs.onmessage = ({ data }) =>
			this.emit('auth', { session: data?.session ?? null });
	}

	private onMessage(msg: unknown) {
		const message = msg as
			| (BroadcastEvent & {
					id?: string;
					ok?: boolean;
					data?: unknown;
					error?: string;
					instance?: string;
			  })
			| null
			| undefined;
		if (message?.instance) this.instance = message.instance;
		if (message?.type === 'ready' || message?.type === 'auth') {
			this.emit(message.type, message);
			return;
		}
		if (message?.type === 'ws.message') {
			this.emit('ws.message', message.data);
			return;
		}
		if (message?.type === 'ws.status') {
			this.emit('ws.status', message);
			return;
		}

		const id = message?.id;
		const ok = message?.ok;
		const data = message?.data;
		const error = message?.error;
		if (id && this.pending.has(id)) {
			const pending = this.pending.get(id);
			if (!pending) return;
			const { resolve, reject } = pending;
			this.pending.delete(id);
			ok ? resolve(data) : reject(new Error(error));
		}
	}

	private send<T>(type: string, payload?: unknown): Promise<T> {
		const id = crypto.randomUUID();
		return new Promise<T>((resolve, reject) => {
			if (!this.wsWorker)
				return reject(new Error('WebSocket worker unavailable'));
			this.pending.set(id, {
				resolve: resolve as (value: unknown) => void,
				reject,
			});
			this.wsWorker.postMessage({ id, type, payload });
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

	// Auth (via WebSocket worker)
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

	// WebSocket (via dedicated worker)
	connectWebSocket(wsUrl?: string): Promise<WebSocketStatus> {
		return this.send<WebSocketStatus>('ws.connect', { wsUrl });
	}

	disconnectWebSocket(): Promise<void> {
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
		return this.on('ws.status', callback as (payload: unknown) => void);
	}

	terminate() {
		this.wsWorker?.terminate();
		this.wsWorker = undefined;
		this.offAuth?.();
		this.authJs?.close();
		this.workerPool?.terminate();
		this.listeners.clear();
		for (const { reject } of this.pending.values()) {
			reject(new Error('WebSocket worker stopped'));
		}
		this.pending.clear();
	}
}
