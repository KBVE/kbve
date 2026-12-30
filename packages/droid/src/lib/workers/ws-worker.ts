/// <reference lib="webworker" />
import { expose } from 'comlink';

interface SharedWorkerGlobalScope extends Worker {
	onconnect: (event: MessageEvent) => void;
	navigator?: WorkerNavigator;
}
declare const self: SharedWorkerGlobalScope;

let ws: WebSocket | null = null;

// ---------------------------------------------------------------------------
// Transport channels
//
// `kbve_ws_data`   — raw WebSocket payloads for the db-worker to persist.
//                    Payload: { type: 'ws.store', format, data, ts }
//
// `kbve_ws_events` — status + message events for UI consumers (chat service,
//                    presence, overlays, etc.).
//                    Payload:
//                      { type: 'status',  status: string }
//                      { type: 'message', format: 'text',   data: string, id, ts }
//                      { type: 'message', format: 'binary', data: Uint8Array, id, ts }
//                    `id` is the frame's, the same in every tab, so tabs that
//                    each persist what they parse write the same rows.
//
// Keeping persistence and UI on separate channels means each consumer only
// sees what it cares about, and a new subscriber (e.g. cross-tab presence)
// drops in without filtering db-bound payloads.
//
// Historical note: an earlier design exposed onMessage(cb) / onStatus(cb)
// through Comlink. That failed with DataCloneError because Comlink forwards
// method args via postMessage, and functions are not structured-cloneable.
// If a future strategy wants a different transport (SharedArrayBuffer,
// MessagePort, proxied-Comlink callbacks), add it alongside — don't remove
// the BroadcastChannel path, it's the fallback that works everywhere.
// ---------------------------------------------------------------------------
const dbChannel =
	typeof BroadcastChannel !== 'undefined'
		? new BroadcastChannel('kbve_ws_data')
		: null;

const eventsChannel =
	typeof BroadcastChannel !== 'undefined'
		? new BroadcastChannel('kbve_ws_events')
		: null;

// Heartbeat
let heartbeatTimer: ReturnType<typeof setInterval> | null = null;
let lastPongTime = 0;
const HEARTBEAT_INTERVAL_MS = 30000;
const HEARTBEAT_TIMEOUT_MS = 60000;

// Server-side idle close. The gateway closes with this code when it has seen
// no frame from us for its idle window — a throttled background tab, a slept
// machine, a dead network. Auto-reconnecting from a worker that can't see the
// document would just burn retries while nobody is looking, so we surface it
// as its own status and let the page reconnect when the user comes back.
const IDLE_CLOSE_CODE = 4001;

// Every page using the socket holds this lock shared. The worker outlives
// those pages while any other tab of the site keeps it alive, and a socket
// nobody reads never answers the server's PING: ergo drops it, the worker
// redials with the stored token, and a session that never joins a channel
// cycles for as long as the browser is open.
const WS_CONSUMER_LOCK = 'kbve-ws-consumer';

async function hasConsumers(): Promise<boolean> {
	const locks = self.navigator?.locks;
	if (!locks?.query) return true;
	const { held = [], pending = [] } = await locks.query();
	return [...held, ...pending].some((l) => l.name === WS_CONSUMER_LOCK);
}

let frameSeq = 0;

let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
let reconnectAttempts = 0;
let lastUrl: string | null = null;
let lastProtocols: string[] = [];
const MAX_RECONNECT_ATTEMPTS = 5;
const RECONNECT_BASE_MS = 1000;
const RECONNECT_MAX_MS = 30000;
const RECONNECT_JITTER_MS = 500;

export function reconnectDelayMs(attempt: number): number {
	const exp = Math.min(
		RECONNECT_MAX_MS,
		RECONNECT_BASE_MS * 2 ** Math.max(0, attempt - 1),
	);
	const jitter = Math.floor(Math.random() * RECONNECT_JITTER_MS);
	return exp + jitter;
}

function startHeartbeat() {
	stopHeartbeat();
	heartbeatTimer = setInterval(async () => {
		if (!ws || ws.readyState !== WebSocket.OPEN) {
			stopHeartbeat();
			return;
		}
		if (!(await hasConsumers())) {
			console.log('[WS] No page holds the socket — closing');
			void wsInstanceAPI.close();
			return;
		}
		if (lastPongTime > 0 && Date.now() - lastPongTime > HEARTBEAT_TIMEOUT_MS) {
			console.warn('[WS] Heartbeat timeout — closing connection');
			stopHeartbeat();
			ws.close(1001, 'Heartbeat timeout');
			return;
		}
		try {
			ws.send(JSON.stringify({ type: 'ping' }));
		} catch (err) {
			console.error('[WS] Failed to send heartbeat:', err);
		}
	}, HEARTBEAT_INTERVAL_MS);
}

function stopHeartbeat() {
	if (heartbeatTimer) {
		clearInterval(heartbeatTimer);
		heartbeatTimer = null;
	}
}

function broadcastStatus(
	status: string,
	detail?: { code?: number; reason?: string; wasClean?: boolean },
) {
	eventsChannel?.postMessage({ type: 'status', status, ...detail });
}

function attemptReconnect() {
	if (!lastUrl || reconnectAttempts >= MAX_RECONNECT_ATTEMPTS) {
		if (reconnectAttempts >= MAX_RECONNECT_ATTEMPTS) {
			console.error(
				`[WS] Max reconnect attempts (${MAX_RECONNECT_ATTEMPTS}) reached`,
			);
			broadcastStatus('failed');
		}
		return;
	}

	reconnectAttempts++;
	const delay = reconnectDelayMs(reconnectAttempts);
	console.log(
		`[WS] Reconnecting (${reconnectAttempts}/${MAX_RECONNECT_ATTEMPTS}) in ${delay}ms...`,
	);
	broadcastStatus('reconnecting');

	reconnectTimer = setTimeout(async () => {
		if (!lastUrl) return;
		if (!(await hasConsumers())) {
			void wsInstanceAPI.close();
			return;
		}
		wsInstanceAPI.connect(lastUrl, lastProtocols);
	}, delay);
}

// ---------------------------------------------------------------------------
// WebSocket API exposed via Comlink
//
// Only commands that carry structured-cloneable data cross this bridge
// (strings, typed arrays). Event subscription is deliberately NOT here —
// it lives on the BroadcastChannel side to avoid DataCloneError when a
// caller passes a raw function.
// ---------------------------------------------------------------------------
const wsInstanceAPI = {
	/** `protocols` may carry the sign-in token, so they are never logged. */
	async connect(url: string, protocols: string[] = []) {
		// A second tab arriving mid-handshake must not tear down the first's
		// socket; it learns the outcome from the status broadcast.
		if (
			ws &&
			(ws.readyState === WebSocket.OPEN ||
				(ws.readyState === WebSocket.CONNECTING &&
					url === lastUrl &&
					protocols.join() === lastProtocols.join()))
		) {
			return;
		}

		// Clean up any existing connection
		if (ws) {
			ws.onclose = null;
			ws.close();
			ws = null;
		}

		lastUrl = url;
		lastProtocols = protocols;
		const safeUrl = url.replace(/(token=)[^&]+/i, '$1<redacted>');
		console.log('[WS] Connecting to', safeUrl);
		ws = new WebSocket(url, protocols);
		ws.binaryType = 'arraybuffer';

		ws.onopen = () => {
			console.log('[WS] Connected:', safeUrl);
			reconnectAttempts = 0;
			lastPongTime = Date.now();
			startHeartbeat();
			broadcastStatus('connected');
		};

		ws.onmessage = (e) => {
			try {
				// Handle JSON pong responses
				if (typeof e.data === 'string') {
					try {
						const parsed = JSON.parse(e.data);
						if (parsed.type === 'pong') {
							lastPongTime = Date.now();
							return;
						}
					} catch {
						// Not JSON, pass through
					}
				}

				const ts = Date.now();
				const id = `${ts}-${++frameSeq}`;

				// Fan out to db-worker (persistence pipeline).
				// Structured-cloneable payloads only — strings and
				// Uint8Array are both safe across BroadcastChannel.
				if (dbChannel) {
					if (typeof e.data === 'string') {
						dbChannel.postMessage({
							type: 'ws.store',
							format: 'text',
							data: e.data,
							ts,
						});
					} else if (e.data instanceof ArrayBuffer) {
						dbChannel.postMessage({
							type: 'ws.store',
							format: 'binary',
							data: new Uint8Array(e.data),
							ts,
						});
					}
				}

				// Fan out to UI consumers (chat service, presence, etc.).
				// Same structured-cloneable constraint applies.
				if (eventsChannel) {
					if (typeof e.data === 'string') {
						eventsChannel.postMessage({
							type: 'message',
							format: 'text',
							data: e.data,
							id,
							ts,
						});
					} else if (e.data instanceof ArrayBuffer) {
						eventsChannel.postMessage({
							type: 'message',
							format: 'binary',
							data: new Uint8Array(e.data),
							id,
							ts,
						});
					}
				}
			} catch (err) {
				console.error('[WS] Failed to forward message', err);
			}
		};

		ws.onerror = (e) => {
			console.error('[WS] Error event:', e);
			broadcastStatus('error', {
				reason: 'WebSocket error event (no detail in browser API)',
			});
		};

		ws.onclose = (event) => {
			console.log(
				`[WS] Disconnected code=${event.code} reason="${event.reason}" wasClean=${event.wasClean}`,
			);
			ws = null;
			stopHeartbeat();
			const idle = event.code === IDLE_CLOSE_CODE;
			broadcastStatus(idle ? 'idle' : 'disconnected', {
				code: event.code,
				reason: event.reason,
				wasClean: event.wasClean,
			});

			if (event.code !== 1000 && !idle) {
				attemptReconnect();
			}
		};
	},

	async send(payload: Uint8Array) {
		if (ws?.readyState === WebSocket.OPEN) {
			// Cast narrows Uint8Array<ArrayBufferLike> to BufferSource for
			// WebSocket.send. Newer TS DOM lib parameterizes Uint8Array over
			// ArrayBuffer | SharedArrayBuffer, but send() only accepts
			// ArrayBuffer-backed views. Every caller here posts a freshly
			// encoded payload (Uint8Array from TextEncoder or similar), so
			// the backing buffer is always a plain ArrayBuffer.
			ws.send(payload as BufferSource);
		} else {
			console.warn('[WS] Tried to send while disconnected');
		}
	},

	async close() {
		if (reconnectTimer) {
			clearTimeout(reconnectTimer);
			reconnectTimer = null;
		}
		stopHeartbeat();
		reconnectAttempts = 0;
		lastUrl = null;
		lastProtocols = [];
		ws?.close(1000, 'Client request');
		ws = null;
		broadcastStatus('disconnected');
	},

	async getStatus(): Promise<string> {
		if (!ws) return 'disconnected';
		const map: Record<number, string> = {
			[WebSocket.CONNECTING]: 'connecting',
			[WebSocket.OPEN]: 'connected',
			[WebSocket.CLOSING]: 'closing',
			[WebSocket.CLOSED]: 'disconnected',
		};
		return map[ws.readyState] || 'unknown';
	},
};

export type WSInstance = typeof wsInstanceAPI;

const ports = new Set<MessagePort>();

self.onconnect = (event: MessageEvent) => {
	const port = event.ports[0];
	const isFirst = ports.size === 0;
	ports.add(port);
	port.start();
	port.postMessage({ type: isFirst ? 'first-connect' : 'reconnect' });
	port.addEventListener('message', (e: MessageEvent) => {
		if (e.data?.type === 'close') ports.delete(port);
	});
	expose(wsInstanceAPI, port);
};
