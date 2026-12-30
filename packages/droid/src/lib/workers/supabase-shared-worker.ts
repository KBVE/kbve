/// <reference lib="webworker" />
// Supabase SharedWorker: Handles auth and WebSocket connections
// Shared across tabs via MessagePort, or one per tab as a plain Worker

import {
	createClient,
	type Session,
	type SupabaseClient,
} from '@supabase/supabase-js';
import Dexie, { type Table } from 'dexie';
import { getWorkerCommunication } from '../gateway/WorkerCommunication';
import { sessionKey } from '../gateway/localSession';
import { onSessionEnded, sessionId, storedSessionId } from '../session-ended';

type ClientConfig = {
	url: string;
	anonKey: string;
	options?: Record<string, unknown>;
};

type Req = { config?: ClientConfig } & (
	| {
			id: string;
			type: 'init';
			payload: {
				url: string;
				anonKey: string;
				options?: Record<string, unknown>;
			};
	  }
	| { id: string; type: 'getSession' }
	| {
			id: string;
			type: 'signInWithPassword';
			payload: { email: string; password: string };
	  }
	| { id: string; type: 'signOut' }
	| {
			id: string;
			type: 'from.select';
			payload: {
				table: string;
				columns?: string;
				match?: Record<string, unknown>;
				limit?: number;
			};
	  }
	| {
			id: string;
			type: 'from.insert';
			payload: {
				table: string;
				data: Record<string, unknown> | Record<string, unknown>[];
			};
	  }
	| {
			id: string;
			type: 'from.update';
			payload: {
				table: string;
				data: Record<string, unknown>;
				match: Record<string, unknown>;
			};
	  }
	| {
			id: string;
			type: 'from.upsert';
			payload: {
				table: string;
				data: Record<string, unknown> | Record<string, unknown>[];
			};
	  }
	| {
			id: string;
			type: 'from.delete';
			payload: { table: string; match: Record<string, unknown> };
	  }
	| {
			id: string;
			type: 'rpc';
			payload: { fn: string; args?: Record<string, unknown> };
	  }
	| { id: string; type: 'ws.connect'; payload?: { wsUrl?: string } }
	| { id: string; type: 'ws.disconnect' }
	| { id: string; type: 'ws.send'; payload: { data: unknown } }
	| { id: string; type: 'ws.status' }
	| { id: string; type: 'leave' }
	| { id: string; type: 'alive' }
);

type Res =
	| { id: string; ok: true; data?: unknown }
	| { id: string; ok: false; error: string };

const ports = new Set<MessagePort>();

// A closed tab's port neither throws nor says goodbye, so a leave asks the rest who is still there.
const PROBE_MS = 1_000;
let unanswered: Set<MessagePort> | null = null;
let probing: ReturnType<typeof setTimeout> | undefined;
let dropped = false;
let idle = false;

// A frozen tab may still wake, so once one was dropped the worker stops refreshing rather than close under it.
function rest() {
	clearTimeout(probing);
	unanswered = null;
	if (!dropped) return self.close();
	idle = true;
	void client?.auth.stopAutoRefresh();
}

function join(port: MessagePort) {
	ports.add(port);
	if (!idle) return;
	idle = false;
	void client?.auth.startAutoRefresh();
}

function probe() {
	if (unanswered) return;
	unanswered = new Set(ports);
	for (const p of unanswered) {
		try {
			p.postMessage({ type: 'probe' });
		} catch {
			ports.delete(p);
		}
	}
	probing = setTimeout(() => {
		for (const p of unanswered ?? []) {
			ports.delete(p);
			dropped = true;
		}
		unanswered = null;
		if (ports.size === 0) rest();
	}, PROBE_MS);
}

/** Emit a worker-error event via BroadcastChannel so the main thread can surface it. */
function broadcastError(operation: string, err: unknown) {
	const message = err instanceof Error ? err.message : String(err);
	console.error(`[SharedWorker] ${operation}:`, message);
	comm.broadcast({
		type: 'worker-error',
		data: {
			timestamp: Date.now(),
			worker: 'shared',
			operation,
			message,
		},
	});
}

/** Post to all connected ports, removing dead ones on failure */
function safeBroadcast(msg: unknown) {
	for (const p of ports) {
		try {
			p.postMessage(msg);
		} catch (err) {
			ports.delete(p);
			broadcastError('postMessage', err);
		}
	}
}

// ---- IDB-backed auth storage using Dexie 4 ----
interface KVPair {
	key: string;
	value: string;
}

class AuthDB extends Dexie {
	kv!: Table<KVPair>;

	constructor() {
		super('sb-auth-v2');
		this.version(1).stores({
			kv: 'key',
		});
	}
}

// Sessions signed out on a page. A refresh that was in flight may still answer.
const endedSessions = new Set<string>();

function liveSession(session: Session | null): Session | null {
	const id = sessionId(session?.access_token);
	return id && endedSessions.has(id) ? null : session;
}

class IDBStorage {
	private db: AuthDB;

	constructor() {
		this.db = new AuthDB();
	}

	async getItem(key: string): Promise<string | null> {
		try {
			const item = await this.db.kv.get(key);
			return item?.value ?? null;
		} catch (err) {
			console.error('[Worker IDBStorage] getItem error:', err);
			return null;
		}
	}

	async setItem(key: string, value: string): Promise<void> {
		const id = storedSessionId(value);
		if (id && endedSessions.has(id)) return;
		await this.db.kv.put({ key, value });
	}

	async removeItem(key: string): Promise<void> {
		await this.db.kv.delete(key);
	}

	/** Deletes what is stored of ended sessions; true if a live one is there. */
	async dropEnded(): Promise<boolean> {
		return this.db.transaction('rw', this.db.kv, async () => {
			let live = false;
			for (const { key, value } of await this.db.kv.toArray()) {
				const id = storedSessionId(value);
				if (!id) continue;
				if (endedSessions.has(id)) await this.db.kv.delete(key);
				else live = true;
			}
			return live;
		});
	}
}

// ---- Supabase management ----
let client: SupabaseClient | null = null;
/** Names the Supabase project to tabs sharing the origin's event channel. */
let project: string | null = null;
const storage = new IDBStorage();
const comm = getWorkerCommunication();

// ---- WebSocket management ----
let ws: WebSocket | null = null;
let wsReconnectTimer: ReturnType<typeof setTimeout> | null = null;
let wsReconnectAttempts = 0;
const WS_MAX_RECONNECT_ATTEMPTS = 5;
const WS_RECONNECT_DELAY_MS = 3000;

// ---- Heartbeat management ----
let wsHeartbeatTimer: ReturnType<typeof setInterval> | null = null;
let wsLastPongTime = 0;
const WS_HEARTBEAT_INTERVAL_MS = 30000;
const WS_HEARTBEAT_TIMEOUT_MS = 60000;

function getWebSocketUrl(customUrl?: string): string {
	if (customUrl) return customUrl;
	if (typeof location !== 'undefined') {
		const isLocalhost =
			location.hostname === 'localhost' ||
			location.hostname === '127.0.0.1';
		const protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
		const port = isLocalhost ? '4321' : location.port;
		const host = location.hostname;
		return `${protocol}//${host}${port ? ':' + port : ''}/ws`;
	}
	return 'ws://localhost:4321/ws';
}

async function connectWebSocket(wsUrl?: string) {
	if (
		ws &&
		(ws.readyState === WebSocket.CONNECTING ||
			ws.readyState === WebSocket.OPEN)
	) {
		return;
	}

	if (!client) throw new Error('Supabase client not initialized');

	const {
		data: { session },
		error,
	} = await client.auth.getSession();
	if (error || !session?.access_token) {
		throw new Error('No active session');
	}

	const url = getWebSocketUrl(wsUrl);

	console.log('[SharedWorker] Connecting to WebSocket:', url);
	ws = new WebSocket(url, ['kbve.chat', session.access_token]);

	ws.onopen = () => {
		wsReconnectAttempts = 0;
		wsLastPongTime = Date.now();
		startHeartbeat();

		safeBroadcast({ type: 'ws.status', status: 'connected', url });
		comm.broadcast({
			type: 'ws.status',
			data: { status: 'connected', url },
		});
	};

	ws.onmessage = (event) => {
		try {
			const message = JSON.parse(event.data);
			if (message.type === 'pong') {
				wsLastPongTime = Date.now();
				return;
			}
			safeBroadcast({ type: 'ws.message', data: message });
			comm.broadcast({ type: 'ws.message', data: message });
		} catch (error) {
			broadcastError('ws.onmessage', error);
		}
	};

	ws.onerror = () => {
		broadcastError('ws.connect', 'WebSocket connection error');
		safeBroadcast({
			type: 'ws.status',
			status: 'error',
			error: 'WebSocket connection error',
		});
	};

	ws.onclose = (event) => {
		ws = null;
		stopHeartbeat();

		safeBroadcast({
			type: 'ws.status',
			status: 'disconnected',
			code: event.code,
			reason: event.reason,
		});

		if (
			event.code !== 1000 &&
			wsReconnectAttempts < WS_MAX_RECONNECT_ATTEMPTS
		) {
			wsReconnectAttempts++;
			wsReconnectTimer = setTimeout(() => {
				connectWebSocket(wsUrl).catch(() => {
					/* reconnect best-effort */
				});
			}, WS_RECONNECT_DELAY_MS);
		}
	};
}

function startHeartbeat() {
	stopHeartbeat();
	wsHeartbeatTimer = setInterval(() => {
		if (!ws || ws.readyState !== WebSocket.OPEN) {
			stopHeartbeat();
			return;
		}
		if (
			wsLastPongTime > 0 &&
			Date.now() - wsLastPongTime > WS_HEARTBEAT_TIMEOUT_MS
		) {
			console.warn('[SharedWorker] Heartbeat timeout');
			stopHeartbeat();
			ws.close(1001, 'Heartbeat timeout');
			return;
		}
		try {
			ws.send(JSON.stringify({ type: 'ping' }));
		} catch (error) {
			console.error('[SharedWorker] Failed to send heartbeat:', error);
		}
	}, WS_HEARTBEAT_INTERVAL_MS);
}

function stopHeartbeat() {
	if (wsHeartbeatTimer) {
		clearInterval(wsHeartbeatTimer);
		wsHeartbeatTimer = null;
	}
}

function disconnectWebSocket() {
	if (wsReconnectTimer) {
		clearTimeout(wsReconnectTimer);
		wsReconnectTimer = null;
	}
	stopHeartbeat();
	if (ws) {
		ws.close(1000, 'Requested by client');
		ws = null;
		wsReconnectAttempts = 0;
		safeBroadcast({ type: 'ws.status', status: 'disconnected' });
	}
}

function sendWebSocketMessage(data: unknown) {
	if (!ws || ws.readyState !== WebSocket.OPEN)
		throw new Error('WebSocket not connected');
	const message = typeof data === 'string' ? data : JSON.stringify(data);
	ws.send(message);
}

function getWebSocketStatus() {
	if (!ws) return { status: 'disconnected', readyState: null };
	const readyStateMap: Record<number, string> = {
		[WebSocket.CONNECTING]: 'connecting',
		[WebSocket.OPEN]: 'connected',
		[WebSocket.CLOSING]: 'closing',
		[WebSocket.CLOSED]: 'disconnected',
	};
	return {
		status: readyStateMap[ws.readyState] || 'unknown',
		readyState: ws.readyState,
	};
}

async function ensureClient(
	url: string,
	anonKey: string,
	options: Record<string, unknown> = {},
) {
	if (client) return client;

	try {
		new URL(url);
	} catch {
		throw new Error(`Invalid Supabase URL: ${url}`);
	}

	project = sessionKey(url, options);
	const { auth, ...rest } = options as { auth?: Record<string, unknown> };
	client = createClient(url, anonKey, {
		...rest,
		auth: {
			persistSession: true,
			autoRefreshToken: true,
			...auth,
			storage,
		},
	});

	client.auth.onAuthStateChange(async (event, session) => {
		if (session && !liveSession(session)) return;
		// What this worker's first load found, perhaps in error, changed nothing.
		publishSession(session, event !== 'INITIAL_SESSION');
	});

	return client;
}

/** Tells every tab, and the worker pool; the JSON round-trip drops what postMessage cannot clone. */
function publishSession(session: Session | null, toOtherTabs = true) {
	const safe = session ? JSON.parse(JSON.stringify(session)) : null;
	safeBroadcast({ type: 'auth', session: safe });
	if (toOtherTabs) {
		comm.broadcast({ type: 'auth', data: { session: safe, project, instance } });
	}
}

onSessionEnded(async (id) => {
	endedSessions.add(id);
	const signedInAgain = await storage.dropEnded().catch((err) => {
		console.error('[SharedWorker] ended session not dropped:', err);
		return false;
	});
	if (!signedInAgain) publishSession(null);
});

/** JSON round-trip to strip non-cloneable refs (functions, circular) before postMessage. */
function cloneSafe(obj: Res): Res {
	try {
		return JSON.parse(JSON.stringify(obj));
	} catch {
		// JSON.stringify failed (circular refs, BigInt, etc.)
		// Return a safe error response instead of the non-cloneable original
		return {
			id: (obj as { id?: string }).id ?? 'unknown',
			ok: false,
			error: 'Response contained non-serializable data',
		};
	}
}

const instance = crypto.randomUUID();

function reply(port: MessagePort, msg: Res) {
	port.postMessage({ ...cloneSafe(msg), instance });
}

function connect(port: MessagePort) {
	join(port);

	port.onmessage = async (e: MessageEvent<Req>) => {
		const m = e.data;
		unanswered?.delete(port);
		if (m.type === 'alive') return;
		if (m.type !== 'leave' && !ports.has(port)) join(port);
		try {
			if (m.config) {
				await ensureClient(
					m.config.url,
					m.config.anonKey,
					m.config.options,
				);
			}
			switch (m.type) {
				case 'init': {
					const c = await ensureClient(
						m.payload.url,
						m.payload.anonKey,
						m.payload.options,
					);
					const { data, error } = await c.auth.getSession();
					if (error) throw error;
					reply(port, {
						id: m.id,
						ok: true,
						data: { session: liveSession(data.session) },
					});
					break;
				}
				case 'getSession': {
					if (!client) throw new Error('Not initialized');
					const { data, error } = await client.auth.getSession();
					if (error) throw error;
					reply(port, {
						id: m.id,
						ok: true,
						data: { session: liveSession(data.session) },
					});
					break;
				}
				case 'signInWithPassword': {
					if (!client) throw new Error('Not initialized');
					const { email, password } = m.payload;
					const { data, error } =
						await client.auth.signInWithPassword({
							email,
							password,
						});
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'signOut': {
					if (!client) throw new Error('Not initialized');
					const { error } = await client.auth.signOut();
					if (error) throw error;
					reply(port, { id: m.id, ok: true });
					break;
				}
				case 'from.select': {
					if (!client) throw new Error('Not initialized');
					let query = client
						.from(m.payload.table)
						.select(m.payload.columns ?? '*');
					if (m.payload.match) query = query.match(m.payload.match);
					if (m.payload.limit) query = query.limit(m.payload.limit);
					const { data, error } = await query;
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'from.insert': {
					if (!client) throw new Error('Not initialized');
					const { data, error } = await client
						.from(m.payload.table)
						.insert(m.payload.data)
						.select();
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'from.update': {
					if (!client) throw new Error('Not initialized');
					const { data, error } = await client
						.from(m.payload.table)
						.update(m.payload.data)
						.match(m.payload.match)
						.select();
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'from.upsert': {
					if (!client) throw new Error('Not initialized');
					const { data, error } = await client
						.from(m.payload.table)
						.upsert(m.payload.data)
						.select();
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'from.delete': {
					if (!client) throw new Error('Not initialized');
					const { data, error } = await client
						.from(m.payload.table)
						.delete()
						.match(m.payload.match)
						.select();
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'rpc': {
					if (!client) throw new Error('Not initialized');
					const { fn, args } = m.payload;
					const { data, error } = await client.rpc(fn, args ?? {});
					if (error) throw error;
					reply(port, { id: m.id, ok: true, data });
					break;
				}
				case 'ws.connect': {
					await connectWebSocket(m.payload?.wsUrl);
					reply(port, {
						id: m.id,
						ok: true,
						data: getWebSocketStatus(),
					});
					break;
				}
				case 'ws.disconnect': {
					disconnectWebSocket();
					reply(port, { id: m.id, ok: true });
					break;
				}
				case 'ws.send': {
					sendWebSocketMessage(m.payload.data);
					reply(port, { id: m.id, ok: true });
					break;
				}
				case 'ws.status': {
					reply(port, {
						id: m.id,
						ok: true,
						data: getWebSocketStatus(),
					});
					break;
				}
				case 'leave': {
					ports.delete(port);
					if (ports.size > 0) probe();
					else rest();
					break;
				}
				default: {
					const _exhaustive: never = m;
					reply(port, {
						id: (_exhaustive as unknown as { id: string }).id,
						ok: false,
						error: 'Unknown message type',
					});
				}
			}
		} catch (err: unknown) {
			broadcastError(m.type, err);
			reply(port, {
				id: m.id,
				ok: false,
				error: err instanceof Error ? err.message : String(err),
			});
		}
	};

	port.postMessage({ type: 'ready', instance });
}

// A plain Worker has no `onconnect`: its global scope is the port to its page.
if ('onconnect' in self) {
	(self as unknown as SharedWorkerGlobalScope).onconnect = (evt) =>
		connect(evt.ports[0]);
} else {
	connect(self as unknown as MessagePort);
}
