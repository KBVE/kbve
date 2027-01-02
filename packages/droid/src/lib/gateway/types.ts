export interface SupabaseConfig {
	url: string;
	anonKey: string;
	options?: Record<string, unknown>;
}

export interface Session {
	access_token: string;
	refresh_token: string;
	user: Record<string, unknown>;
	expires_at?: number;
}

export interface SessionResponse {
	session: Session | null;
	user?: Record<string, unknown>;
}

export interface WebSocketStatus {
	status: 'connected' | 'disconnected' | 'connecting' | 'error';
	readyState: number | null;
	error?: string;
}

export interface ISupabaseStrategy {
	init(
		url: string,
		anonKey: string,
		options?: Record<string, unknown>,
	): Promise<SessionResponse>;

	on(event: string, callback: (payload: unknown) => void): () => void;

	getSession(): Promise<SessionResponse>;
	signInWithPassword(
		email: string,
		password: string,
	): Promise<SessionResponse>;
	signOut(): Promise<void>;

	select(table: string, opts?: SelectOptions): Promise<unknown[]>;
	insert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]>;
	update(
		table: string,
		data: Record<string, unknown>,
		match: Record<string, unknown>,
	): Promise<unknown[]>;
	upsert(
		table: string,
		data: Record<string, unknown> | Record<string, unknown>[],
	): Promise<unknown[]>;
	delete(table: string, match: Record<string, unknown>): Promise<unknown[]>;
	rpc(fn: string, args?: Record<string, unknown>): Promise<unknown>;

	connectWebSocket(wsUrl?: string): Promise<WebSocketStatus>;
	disconnectWebSocket(): Promise<void>;
	sendWebSocketMessage(data: unknown): Promise<void>;
	getWebSocketStatus(): Promise<WebSocketStatus>;
	onWebSocketMessage(callback: (message: unknown) => void): () => void;
	onWebSocketStatus(callback: (status: WebSocketStatus) => void): () => void;

	terminate(): void;
}

export interface SelectOptions {
	columns?: string;
	match?: Record<string, unknown>;
	limit?: number;
}

export interface WorkerMessage {
	id: string;
	type: string;
	payload?: unknown;
}

export interface WorkerResponse {
	id: string;
	ok: boolean;
	data?: unknown;
	error?: string;
	code?: string;
}

export interface BroadcastEvent {
	type:
		| 'auth'
		| 'ws.message'
		| 'ws.status'
		| 'ready'
		| 'worker-error';
	data?: unknown;
}

export type StrategyType = 'shared-worker' | 'web-worker' | 'direct';

export interface BrowserCapabilities {
	hasSharedWorker: boolean;
	hasWorker: boolean;
	hasBroadcastChannel: boolean;
	isAndroid: boolean;
	isSafari: boolean;
}

export interface GatewayConfig {
	workerUrls?: {
		sharedWorker?: string | URL;
		dbWorker?: string | URL;
		webSocketWorker?: string | URL;
	};
	forceStrategy?: StrategyType;
	poolSize?: number;
}
