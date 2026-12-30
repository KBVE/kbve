// Unified gateway for Supabase operations with automatic strategy selection

import type {
	ISupabaseStrategy,
	SelectOptions,
	SessionResponse,
	WebSocketStatus,
	StrategyType,
	GatewayConfig,
} from './types';
import {
	detectCapabilities,
	selectStrategy,
	logCapabilities,
	getStrategyDescription,
} from './capabilities';
import { SharedWorkerStrategy } from './strategies/SharedWorkerStrategy';
import { WebWorkerStrategy } from './strategies/WebWorkerStrategy';
import { DirectStrategy } from './strategies/DirectStrategy';
import { copied, local, mirrorSession, sessionKey } from './localSession';
import { getWorkerCommunication } from './WorkerCommunication';
import { DroidEvents } from '../workers/events';

// Vite ?worker&url imports — bundles workers as JS and returns their URL
import defaultSharedWorkerUrl from '../workers/supabase-shared-worker?worker&url';
import defaultDbWorkerUrl from '../workers/supabase-db-worker?worker&url';

/**
 * SupabaseGateway: Unified interface for all Supabase operations
 *
 * Automatically selects the best strategy based on browser capabilities:
 * 1. SharedWorker + DB Worker Pool (desktop: Chrome, Firefox, Edge)
 * 2. WebSocket Worker + DB Worker Pool (Android, Safari)
 * 3. Direct/Main thread (fallback)
 *
 * All strategies implement the same interface, so application code is unchanged.
 */
export class SupabaseGateway implements ISupabaseStrategy {
	private strategy: ISupabaseStrategy;
	private strategyType: StrategyType;
	private terminated = false;
	private offWorkerError?: () => void;
	private sessionKey: string | null = null;
	private subscriptions = new Set<{
		attach: (strategy: ISupabaseStrategy) => () => void;
		off: () => void;
	}>();

	constructor(config: GatewayConfig = {}) {
		const capabilities = detectCapabilities();
		logCapabilities(capabilities);

		this.strategyType =
			config.forceStrategy || selectStrategy(capabilities);
		console.log(
			`[SupabaseGateway] Selected strategy: ${getStrategyDescription(this.strategyType)}`,
		);

		const poolSize = config.poolSize ?? 3;
		const workerUrls = config.workerUrls ?? {};

		switch (this.strategyType) {
			case 'shared-worker': {
				const sharedUrl =
					workerUrls.sharedWorker ?? defaultSharedWorkerUrl;
				const dbUrl = workerUrls.dbWorker ?? defaultDbWorkerUrl;
				this.strategy = new SharedWorkerStrategy(
					sharedUrl,
					dbUrl,
					poolSize,
				);
				break;
			}
			case 'web-worker': {
				const wsUrl =
					workerUrls.webSocketWorker ?? defaultSharedWorkerUrl;
				const dbUrl = workerUrls.dbWorker ?? defaultDbWorkerUrl;
				this.strategy = new WebWorkerStrategy(wsUrl, dbUrl, poolSize);
				break;
			}
			case 'direct':
				this.strategy = new DirectStrategy();
				break;
		}

		// Forward worker-error events from BroadcastChannel to DroidEvents
		if (typeof window !== 'undefined') {
			const comm = getWorkerCommunication();
			this.offWorkerError = comm.on('worker-error', (payload) => {
				DroidEvents.emit(
					'worker-error',
					payload as {
						timestamp: number;
						worker: 'shared' | 'db' | 'ws';
						operation: string;
						message: string;
					},
				);
			});
		}
	}

	getStrategyType(): StrategyType {
		return this.strategyType;
	}

	getStrategyDescription(): string {
		return getStrategyDescription(this.strategyType);
	}

	// Delegate all methods to the selected strategy

	async init(
		url: string,
		anonKey: string,
		options?: Record<string, unknown>,
	): Promise<SessionResponse> {
		if (this.strategyType === 'direct') {
			return this.strategy.init(url, anonKey, options);
		}

		const WORKER_INIT_FALLBACK_MS = 3500;
		let stalled = false;
		const ownKey = sessionKey(url, options);
		this.sessionKey = ownKey;
		this.strategy.on('auth', (payload) =>
			mirrorSession((payload as { session?: unknown })?.session, ownKey),
		);
		const primary = (async () => {
			if (
				this.strategyType === 'web-worker' &&
				!(await this.adoptLocalSession(url, options))
			) {
				throw new Error('worker cannot keep the session');
			}
			if (this.terminated) throw new Error('gateway terminated');
			if (stalled) throw new Error('worker init stalled');
			return this.strategy.init(url, anonKey, options);
		})();
		primary.then(
			(result) => mirrorSession(result?.session, ownKey),
			() => undefined,
		);

		let timer: ReturnType<typeof setTimeout> | null = null;
		const fallback = new Promise<never>((_, reject) => {
			timer = setTimeout(() => {
				stalled = true;
				reject(new Error('worker init stalled'));
			}, WORKER_INIT_FALLBACK_MS);
		});

		try {
			const result = await Promise.race([primary, fallback]);
			if (timer) clearTimeout(timer);
			return result;
		} catch (err) {
			if (timer) clearTimeout(timer);
			if (this.terminated) throw err;
			const previousType = this.strategyType;
			console.warn(
				`[SupabaseGateway] ${previousType} init did not complete — switching to direct strategy.`,
				err,
			);
			// Before the replacement reads the session: two clients refreshing
			// one refresh token can have the sign-in revoked.
			this.strategy.terminate();
			this.strategy = new DirectStrategy();
			this.strategyType = 'direct';
			// Before init, which is what reports the stored session.
			for (const sub of this.subscriptions) {
				sub.off = sub.attach(this.strategy);
			}
			DroidEvents.emit('gateway-strategy-fallback', {
				timestamp: Date.now(),
				from: previousType,
				to: 'direct',
				reason: err instanceof Error ? err.message : String(err),
			});
			return this.strategy.init(url, anonKey, options);
		}
	}

	/**
	 * Copies the localStorage sign-in of older releases into IndexedDB, the only
	 * store a worker reads. False when the worker could not keep the session there.
	 */
	private async adoptLocalSession(
		url: string,
		options?: Record<string, unknown>,
	): Promise<boolean> {
		const key = sessionKey(url, options);
		if (!key) return true;
		let store: import('./sessionStorage').SessionStorage | undefined;
		try {
			const { SessionStorage } = await import('./sessionStorage');
			store = new SessionStorage(key);
			return await store.workerCanKeep(key);
		} catch (err) {
			console.warn('[SupabaseGateway] Session not carried over:', err);
			return true;
		} finally {
			await store?.close();
		}
	}

	on(event: string, callback: (payload: unknown) => void): () => void {
		return this.listen((strategy) => strategy.on(event, callback));
	}

	/** Subscribes now, and again on the strategy a fallback switches to. */
	private listen(
		attach: (strategy: ISupabaseStrategy) => () => void,
	): () => void {
		const sub = { attach, off: attach(this.strategy) };
		this.subscriptions.add(sub);
		return () => {
			this.subscriptions.delete(sub);
			sub.off();
		};
	}

	getSession(): Promise<SessionResponse> {
		return this.strategy.getSession();
	}

	signInWithPassword(
		email: string,
		password: string,
	): Promise<SessionResponse> {
		return this.strategy.signInWithPassword(email, password);
	}

	async signOut(): Promise<void> {
		await this.strategy.signOut();
		// A worker signs out of IndexedDB only; the copy adopted from localStorage would come back.
		const raw = this.sessionKey ? local.get(this.sessionKey) : null;
		if (this.sessionKey && raw && copied.has(raw)) {
			local.remove(this.sessionKey);
			copied.forget();
		}
	}

	select(table: string, opts?: SelectOptions): Promise<unknown[]> {
		return this.strategy.select(table, opts);
	}

	insert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]> {
		return this.strategy.insert(table, data);
	}

	update(
		table: string,
		data: Record<string, unknown>,
		match: Record<string, unknown>,
	): Promise<unknown[]> {
		return this.strategy.update(table, data, match);
	}

	upsert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]> {
		return this.strategy.upsert(table, data);
	}

	delete(table: string, match: Record<string, unknown>): Promise<unknown[]> {
		return this.strategy.delete(table, match);
	}

	rpc(fn: string, args?: Record<string, unknown>): Promise<unknown> {
		return this.strategy.rpc(fn, args);
	}

	connectWebSocket(wsUrl?: string): Promise<WebSocketStatus> {
		return this.strategy.connectWebSocket(wsUrl);
	}

	disconnectWebSocket(): Promise<void> {
		return this.strategy.disconnectWebSocket();
	}

	sendWebSocketMessage(data: unknown): Promise<void> {
		return this.strategy.sendWebSocketMessage(data);
	}

	getWebSocketStatus(): Promise<WebSocketStatus> {
		return this.strategy.getWebSocketStatus();
	}

	onWebSocketMessage(callback: (message: unknown) => void): () => void {
		return this.listen((strategy) => strategy.onWebSocketMessage(callback));
	}

	onWebSocketStatus(callback: (status: WebSocketStatus) => void): () => void {
		return this.listen((strategy) => strategy.onWebSocketStatus(callback));
	}

	terminate() {
		this.terminated = true;
		this.subscriptions.clear();
		this.strategy.terminate();
		this.offWorkerError?.();
	}
}
