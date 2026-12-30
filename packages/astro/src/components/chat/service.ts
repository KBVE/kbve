import {
	$activeChannel,
	$caps,
	$channels,
	$connectionStatus,
	$disconnect,
	$error,
	$nick,
	handleIncoming,
	hasMessage,
	makeId,
	onMessage,
	pushMessage,
	seedHistory,
	switchChannel,
	systemMessage,
	WANTED_CAPS,
	type ChatMessage,
	type ConnectionStatus,
} from './lib/store';
import { withDeadline } from '../../auth/deadline';
import { $authToken, decodeJwtUsername, freshToken } from './auth';

export * from './lib/store';

const encoder = new TextEncoder();
const decoder = new TextDecoder();

// ---------------------------------------------------------------------------
// Worker → UI bridge
//
// The ws-worker posts status + message events on the `kbve_ws_events`
// BroadcastChannel. We subscribe here instead of calling kbve.ws.onMessage
// / kbve.ws.onStatus through Comlink — Comlink forwards method args via
// postMessage, and functions aren't structured-cloneable, so passing raw
// callbacks across the SharedWorker boundary raised DataCloneError and
// killed the connection handshake before it completed.
//
// Keeping the subscription at module scope means reconnects reuse the same
// channel instead of stacking subscriptions on every connect() call.
// ---------------------------------------------------------------------------
let eventsChannel: BroadcastChannel | null = null;

// IRC does not echo a PRIVMSG to its sender, and the socket is shared, so a
// line sent from one tab reaches the others only through here.
let sentChannel: BroadcastChannel | null = null;

const HISTORY_LIMIT = 200;
const SERVER_HISTORY_LIMIT = 100;
const PERSIST_DELAY_MS = 250;
const TYPING_RESEND_MS = 3000;
const CONNECT_DEADLINE_MS = 15_000;

interface StoredMessage {
	id: string;
	channel: string;
	ts: number;
	nick: string;
	content: string;
	type: string;
	platform?: string;
	eventTag?: string;
	msgid?: string;
	replyTo?: string;
}

interface MessageStore {
	putChatMessages(rows: StoredMessage[]): Promise<void>;
	getChatMessages(channel: string, limit: number): Promise<StoredMessage[]>;
}

function messageStore(): MessageStore | null {
	return ((window as any).kbve?.api as MessageStore | undefined) ?? null;
}

let pending: StoredMessage[] = [];
let persistTimer: ReturnType<typeof setTimeout> | null = null;

function persist(msg: ChatMessage): void {
	if (msg.type !== 'message' && msg.type !== 'event') return;
	pending.push({
		id: msg.id,
		channel: msg.channel,
		ts: msg.timestamp,
		nick: msg.nick,
		content: msg.content,
		type: msg.type,
		...(msg.platform ? { platform: msg.platform } : {}),
		...(msg.eventTag ? { eventTag: msg.eventTag } : {}),
		...(msg.msgid ? { msgid: msg.msgid } : {}),
		...(msg.replyTo ? { replyTo: msg.replyTo } : {}),
	});
	persistTimer ??= setTimeout(() => {
		persistTimer = null;
		const rows = pending;
		pending = [];
		messageStore()
			?.putChatMessages(rows)
			.catch((err) => console.warn('[chat] history write failed', err));
	}, PERSIST_DELAY_MS);
}

const loadedHistory = new Set<string>();

/** Fills a channel from IndexedDB once per page; live lines win on overlap. */
export async function loadHistory(channel: string): Promise<void> {
	if (loadedHistory.has(channel)) return;
	const store = messageStore();
	if (!store) return;
	loadedHistory.add(channel);
	try {
		const rows = await store.getChatMessages(channel, HISTORY_LIMIT);
		seedHistory(
			channel,
			rows.map((r) => ({
				id: r.id,
				nick: r.nick,
				content: r.content,
				channel: r.channel,
				timestamp: r.ts,
				type: r.type as ChatMessage['type'],
				...(r.platform ? { platform: r.platform } : {}),
				...(r.eventTag ? { eventTag: r.eventTag } : {}),
				...(r.msgid ? { msgid: r.msgid } : {}),
				...(r.replyTo ? { replyTo: r.replyTo } : {}),
			})),
		);
	} catch (err) {
		loadedHistory.delete(channel);
		console.warn('[chat] history read failed', err);
	}
}

function sendRaw(line: string): void {
	(window as any).kbve?.ws?.send(encoder.encode(`${line}\r\n`));
}

const askedServerHistory = new Set<string>();

/** Ergo's backscroll for a channel, once per socket; the batch lands in every tab. */
function requestServerHistory(channel: string): void {
	if (!$caps.get().has('draft/chathistory')) return;
	if (askedServerHistory.has(channel)) return;
	askedServerHistory.add(channel);
	sendRaw(`CHATHISTORY LATEST ${channel} * ${SERVER_HISTORY_LIMIT}`);
}

// Set while a user-initiated disconnect is in flight. The worker's close event
// looks identical to a dropped socket, and we don't want the "connection lost"
// banner for a disconnect the user asked for.
let intentionalClose = false;

function ensureEventsSubscription(): void {
	if (eventsChannel) return;
	if (typeof BroadcastChannel === 'undefined') {
		console.warn(
			'[chat] BroadcastChannel unavailable — ws events will not reach the UI',
		);
		return;
	}

	onMessage(persist);

	sentChannel = new BroadcastChannel('kbve_chat_sent');
	sentChannel.onmessage = (e: MessageEvent) => {
		const msg = e.data as ChatMessage | undefined;
		if (!msg?.id || hasMessage(msg.channel, msg.id)) return;
		pushMessage(msg);
	};

	eventsChannel = new BroadcastChannel('kbve_ws_events');
	eventsChannel.onmessage = (e: MessageEvent) => {
		const evt = e.data;
		if (!evt || typeof evt !== 'object') return;

		if (evt.type === 'status') {
			const status = evt.status as string;
			const code = typeof evt.code === 'number' ? evt.code : undefined;
			const reason = typeof evt.reason === 'string' ? evt.reason : '';
			const wasClean =
				typeof evt.wasClean === 'boolean' ? evt.wasClean : undefined;

			if (status === 'connected') {
				// Adoption may already have marked this tab connected when the
				// worker's own event lands late.
				if ($connectionStatus.get() === 'connected') return;
				$connectionStatus.set('connected');
				$error.set('');
				$disconnect.set(null);
				systemMessage($activeChannel.get(), 'Connected to IRC');
			} else if (status === 'idle') {
				// Gateway closed us out for inactivity. The worker does not
				// auto-retry this one — the page decides when to come back.
				$connectionStatus.set('idle');
				$disconnect.set({
					kind: 'idle',
					code,
					reason: reason || 'idle timeout',
					at: Date.now(),
				});
				const message = 'Disconnected for inactivity';
				$error.set(message);
				systemMessage(
					$activeChannel.get(),
					`${message} — reconnect to rejoin the channel`,
				);
			} else if (status === 'disconnected' && intentionalClose) {
				intentionalClose = false;
				$connectionStatus.set('disconnected');
				$disconnect.set(null);
				$error.set('');
			} else if (status === 'disconnected' || status === 'error') {
				$connectionStatus.set(status as ConnectionStatus);
				const detail =
					code !== undefined
						? `code=${code}${reason ? ` reason="${reason}"` : ''}${
								wasClean === false ? ' (abnormal)' : ''
							}`
						: reason || 'no detail';
				const message = `${status === 'error' ? 'WS error' : 'Disconnected'}: ${detail}`;
				console.warn('[chat]', message, evt);
				$error.set(message);
				$disconnect.set({
					kind: 'network',
					code,
					reason,
					at: Date.now(),
				});
				systemMessage($activeChannel.get(), message);
			} else if (status === 'reconnecting') {
				$connectionStatus.set('connecting');
				systemMessage($activeChannel.get(), 'Reconnecting…');
			} else if (status === 'failed') {
				$connectionStatus.set('error');
				$error.set('Reconnect failed — give up after retries');
				$disconnect.set({ kind: 'failed', at: Date.now() });
				systemMessage(
					$activeChannel.get(),
					'Reconnect failed — give up after retries',
				);
			}
			return;
		}

		if (evt.type === 'message') {
			const data = evt.data;
			const text =
				typeof data === 'string'
					? data
					: decoder.decode(
							data instanceof ArrayBuffer ? new Uint8Array(data) : data,
						);
			const frame =
				typeof evt.id === 'string' && typeof evt.ts === 'number'
					? { id: evt.id, ts: evt.ts }
					: undefined;
			handleIncoming(
				text,
				{
					onPing: (token) => {
						const kbve = (window as any).kbve;
						if (kbve?.ws) {
							kbve.ws.send(encoder.encode(`PONG ${token}\r\n`));
						}
					},
					onWelcome: () => {
						$caps.set(new Set());
						askedServerHistory.clear();
						sendRaw(`CAP REQ :${WANTED_CAPS.join(' ')}`);
						joinChannel($activeChannel.get());
					},
					onCaps: () => {
						for (const channel of $channels.get().keys()) {
							requestServerHistory(channel);
						}
					},
					onSelfJoin: requestServerHistory,
					onNames: (channel) => sendRaw(`WHO ${channel}`),
					onHistory: (_channel, messages) => messages.forEach(persist),
				},
				frame,
			);
			return;
		}
	};
}

let connecting: Promise<void> | null = null;
let leaseHeld = false;

/** Held until the page goes, so the worker can tell when no page reads the socket. */
function holdSocketLease(): Promise<void> {
	if (leaseHeld || typeof navigator === 'undefined' || !navigator.locks)
		return Promise.resolve();
	leaseHeld = true;
	return new Promise((granted) => {
		void navigator.locks.request('kbve-ws-consumer', { mode: 'shared' }, () => {
			granted();
			return new Promise(() => {});
		});
	});
}

export function connect(wsUrl: string, token?: string): Promise<void> {
	if ($connectionStatus.get() === 'connected') return Promise.resolve();
	// The boot effect can fire again mid-handshake; a second call would reset
	// the status and then adopt the socket its own first call opened.
	connecting ??= openSocket(wsUrl, token).finally(() => {
		connecting = null;
	});
	return connecting;
}

/** Dials again with a token that still works. */
export async function reconnect(wsUrl: string): Promise<void> {
	if (!$authToken.get()) return;
	await connect(wsUrl, await freshToken());
}

async function openSocket(wsUrl: string, token?: string): Promise<void> {
	$connectionStatus.set('connecting');
	$error.set('');
	intentionalClose = false;

	try {
		const kbve = (window as any).kbve;
		if (!kbve?.ws) {
			throw new Error('Droid WebSocket worker not initialized');
		}

		// Subscribe BEFORE connect so we don't miss the initial 'connected'
		// status event from the worker.
		ensureEventsSubscription();
		await holdSocketLease();

		// A dead SharedWorker answers nothing, and Comlink would wait for good.
		await withDeadline(
			kbve.ws.connect(wsUrl, token ? ['kbve.chat', token] : []),
			CONNECT_DEADLINE_MS,
		);

		// Another tab already holds the socket: its 'connected' and the IRC
		// welcome went out before this tab was listening.
		if (
			$connectionStatus.get() === 'connecting' &&
			(await kbve.ws.getStatus()) === 'connected'
		) {
			adoptOpenSocket(token);
		}
	} catch (err: any) {
		$connectionStatus.set('error');
		$error.set(err.message ?? 'Connection failed');
		$disconnect.set({ kind: 'failed', at: Date.now() });
	}
}

function adoptOpenSocket(token?: string): void {
	$connectionStatus.set('connected');
	$error.set('');
	$disconnect.set(null);
	if (!$nick.get() && token) {
		const name = decodeJwtUsername(token);
		if (name) $nick.set(name);
	}
	// The socket may have been redialled by the worker with no page reading
	// it, and so never joined. Ergo ignores a JOIN to a channel already
	// joined, and NAMES then fills this tab's member list either way.
	const channel = $activeChannel.get();
	trackChannel(channel);
	sendRaw(`JOIN ${channel}`);
	sendRaw(`NAMES ${channel}`);
	// The caps were acknowledged before this tab listened; LIST repeats them.
	sendRaw('CAP LIST');
	systemMessage(channel, 'Connected to IRC');
}

export async function disconnect(): Promise<void> {
	intentionalClose = true;
	try {
		const kbve = (window as any).kbve;
		if (kbve?.ws) await kbve.ws.close();
	} finally {
		$connectionStatus.set('disconnected');
		$disconnect.set(null);
		systemMessage($activeChannel.get(), 'Disconnected from IRC');
	}
}

export async function sendMessage(
	content: string,
	replyTo?: string,
): Promise<void> {
	const channel = $activeChannel.get();
	const nick = $nick.get();

	if (!content.trim()) return;

	const kbve = (window as any).kbve;
	if (!kbve?.ws) return;

	const caps = $caps.get();
	const reply = replyTo && caps.has('message-tags') ? replyTo : undefined;
	const raw = `${reply ? `@+draft/reply=${reply} ` : ''}PRIVMSG ${channel} :${content}\r\n`;
	await kbve.ws.send(encoder.encode(raw));
	typingSentAt = 0;

	// With echo-message the line comes back through the socket to every tab,
	// carrying its msgid, and a line the gateway blocked never comes back.
	if (caps.has('echo-message')) return;

	const msg: ChatMessage = {
		id: makeId(),
		nick,
		content,
		channel,
		timestamp: Date.now(),
		type: 'message',
		...(reply ? { replyTo: reply } : {}),
	};
	pushMessage(msg);
	sentChannel?.postMessage(msg);
}

let typingSentAt = 0;
let typingChannel = '';

/** Tells the channel the composer has text, or that it was cleared. */
export function notifyTyping(active: boolean): void {
	if (!$caps.get().has('message-tags')) return;
	if ($connectionStatus.get() !== 'connected') return;
	const now = Date.now();
	const channel = $activeChannel.get();
	if (active) {
		if (channel === typingChannel && now - typingSentAt < TYPING_RESEND_MS)
			return;
		if (typingSentAt && channel !== typingChannel) notifyTyping(false);
		typingSentAt = now;
		typingChannel = channel;
		sendRaw(`@+typing=active TAGMSG ${channel}`);
	} else if (typingSentAt) {
		typingSentAt = 0;
		sendRaw(`@+typing=done TAGMSG ${typingChannel}`);
	}
}

export function joinChannel(channel: string): void {
	const kbve = (window as any).kbve;
	if (!kbve?.ws) return;

	const raw = `JOIN ${channel}\r\n`;
	kbve.ws.send(encoder.encode(raw));
	trackChannel(channel);
}

function trackChannel(channel: string): void {
	const channels = new Map($channels.get());
	if (!channels.has(channel)) {
		channels.set(channel, {
			name: channel,
			topic: '',
			users: [],
			unread: 0,
		});
		$channels.set(channels);
	}
	switchChannel(channel);
	void loadHistory(channel);
}

export function partChannel(channel: string): void {
	const kbve = (window as any).kbve;
	if (!kbve?.ws) return;

	const raw = `PART ${channel}\r\n`;
	kbve.ws.send(encoder.encode(raw));

	const channels = new Map($channels.get());
	channels.delete(channel);
	$channels.set(channels);

	const remaining = Array.from(channels.keys());
	if (remaining.length > 0) {
		switchChannel(remaining[0]);
	}
}
