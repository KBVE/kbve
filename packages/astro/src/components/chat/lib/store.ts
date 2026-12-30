import { atom, computed } from 'nanostores';
import { parseIrcLine, decodeIrcTrailing } from '@kbve/chat';

export interface ChatMessage {
	id: string;
	nick: string;
	content: string;
	channel: string;
	timestamp: number;
	type: 'message' | 'join' | 'part' | 'system' | 'notice' | 'event';
	platform?: string;
	eventTag?: string;
	payload?: Record<string, unknown>;
	/** Ergo's id for the line, which a reply can point at. */
	msgid?: string;
	replyTo?: string;
}

export interface ChannelState {
	name: string;
	topic: string;
	users: string[];
	unread: number;
	ops?: string[];
}

export type ConnectionStatus =
	| 'disconnected'
	| 'connecting'
	| 'connected'
	| 'idle'
	| 'error';

export type DisconnectKind = 'idle' | 'network' | 'failed';

export interface DisconnectInfo {
	kind: DisconnectKind;
	code?: number;
	reason?: string;
	at: number;
}

export const IDLE_CLOSE_CODE = 4001;

export const DEFAULT_CHANNEL = '#general';
export const MAX_MESSAGES_PER_CHANNEL = 500;

export const $connectionStatus = atom<ConnectionStatus>('disconnected');
export const $activeChannel = atom<string>(DEFAULT_CHANNEL);
export const $channels = atom<Map<string, ChannelState>>(new Map());
export const $nick = atom<string>('');
export const $error = atom<string>('');
export const $disconnect = atom<DisconnectInfo | null>(null);

/** IRCv3 capabilities the server has acknowledged on the shared socket. */
export const $caps = atom<ReadonlySet<string>>(new Set());

export const WANTED_CAPS = [
	'message-tags',
	'server-time',
	'echo-message',
	'batch',
	'draft/chathistory',
	'away-notify',
];

/**
 * Members with no connection open. ergo keeps an account's client in its
 * channels after its last socket goes, so a phone the browser backgrounded
 * stays a member, marked away, instead of leaving.
 */
export const $away = atom<ReadonlySet<string>>(new Set());

function setAway(nick: string, away: boolean): void {
	const now = $away.get();
	if (now.has(nick) === away) return;
	const next = new Set(now);
	if (away) next.add(nick);
	else next.delete(nick);
	$away.set(next);
}

/** Channel → nick → when that nick's typing notice lapses. */
export const $typing = atom<Record<string, Record<string, number>>>({});

const TYPING_ACTIVE_MS = 6000;

const $messageStore = atom<Map<string, ChatMessage[]>>(new Map());

/**
 * Ticks when a channel's list changes other than by an append -- history
 * merged in under it, or a reset -- so the feed rebuilds then and only then.
 */
export const $feedReset = atom(0);

export const $activeMessages = computed(
	[$messageStore, $activeChannel],
	(store, channel) => store.get(channel) ?? [],
);

export const $channelList = computed([$channels], (channels) =>
	Array.from(channels.values()).sort((a, b) => a.name.localeCompare(b.name)),
);

export const $activeUsers = computed(
	[$channels, $activeChannel],
	(channels, active) => channels.get(active)?.users ?? [],
);

type MessageListener = (msg: ChatMessage) => void;
const listeners = new Set<MessageListener>();

export function onMessage(fn: MessageListener): () => void {
	listeners.add(fn);
	return () => listeners.delete(fn);
}

export function pushMessage(msg: ChatMessage): void {
	const store = new Map($messageStore.get());
	const msgs = store.get(msg.channel) ?? [];
	const updated = [...msgs, msg].slice(-MAX_MESSAGES_PER_CHANNEL);
	store.set(msg.channel, updated);
	$messageStore.set(store);

	for (const fn of listeners) fn(msg);

	if (
		msg.channel !== $activeChannel.get() &&
		(msg.type === 'message' || msg.type === 'event')
	) {
		const channels = new Map($channels.get());
		const ch = channels.get(msg.channel);
		if (ch) {
			channels.set(msg.channel, { ...ch, unread: ch.unread + 1 });
			$channels.set(channels);
		}
	}
}

/** Merges stored history under what has arrived live, by id and then time. */
export function seedHistory(channel: string, history: ChatMessage[]): void {
	if (history.length === 0) return;
	const store = new Map($messageStore.get());
	const live = store.get(channel) ?? [];
	const seen = new Set(
		live.flatMap((m) => (m.msgid ? [m.id, m.msgid] : [m.id])),
	);
	// Lines kept before ergo's msgids reached the client are stored under the
	// worker's frame id, so the server's copy of one only matches by content.
	const sameLine = (a: ChatMessage, b: ChatMessage) =>
		a.nick === b.nick &&
		a.content === b.content &&
		Math.abs(a.timestamp - b.timestamp) < 5000;
	const kept: ChatMessage[] = [];
	for (const m of history) {
		if (seen.has(m.id) || (m.msgid && seen.has(m.msgid))) continue;
		if (live.some((l) => sameLine(l, m)) || kept.some((k) => sameLine(k, m)))
			continue;
		kept.push(m);
		seen.add(m.id);
	}
	if (kept.length === 0) return;
	const merged = [...kept, ...live]
		.sort((a, b) => a.timestamp - b.timestamp)
		.slice(-MAX_MESSAGES_PER_CHANNEL);
	store.set(channel, merged);
	$messageStore.set(store);
	$feedReset.set($feedReset.get() + 1);
}

export function hasMessage(channel: string, id: string): boolean {
	return ($messageStore.get().get(channel) ?? []).some((m) => m.id === id);
}

export function findMessage(
	channel: string,
	id: string,
): ChatMessage | undefined {
	return ($messageStore.get().get(channel) ?? []).find(
		(m) => m.id === id || m.msgid === id,
	);
}

export function setTyping(channel: string, nick: string, until: number): void {
	const all = $typing.get();
	const current = { ...all[channel] };
	if (until > Date.now()) current[nick] = until;
	else if (nick in current) delete current[nick];
	else return;
	$typing.set({ ...all, [channel]: current });
	if (until > Date.now()) {
		setTimeout(
			() => {
				if (($typing.get()[channel]?.[nick] ?? 0) <= Date.now()) {
					setTyping(channel, nick, 0);
				}
			},
			until - Date.now() + 50,
		);
	}
}

export function makeId(): string {
	return `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export function systemMessage(channel: string, content: string): void {
	pushMessage({
		id: makeId(),
		nick: '',
		content,
		channel,
		timestamp: Date.now(),
		type: 'system',
	});
}

export function switchChannel(channel: string): void {
	$activeChannel.set(channel);
	const channels = new Map($channels.get());
	const ch = channels.get(channel);
	if (ch) {
		channels.set(channel, { ...ch, unread: 0 });
		$channels.set(channels);
	}
}

export function resetCore(): void {
	$connectionStatus.set('disconnected');
	$channels.set(new Map());
	$nick.set('');
	$error.set('');
	$disconnect.set(null);
	$messageStore.set(new Map());
	$caps.set(new Set());
	$typing.set({});
	$away.set(new Set());
	batches.clear();
	pendingNames.clear();
	$feedReset.set($feedReset.get() + 1);
}

export interface IncomingHandlers {
	onPing?: (token: string) => void;
	onWelcome?: () => void;
	onCaps?: (caps: ReadonlySet<string>) => void;
	onSelfJoin?: (channel: string) => void;
	/** NAMES has no away flag; WHO is how the list learns who is away. */
	onNames?: (channel: string) => void;
	onHistory?: (channel: string, messages: ChatMessage[]) => void;
}

const batches = new Map<string, { channel: string; messages: ChatMessage[] }>();
const pendingNames = new Map<string, { users: string[]; ops: string[] }>();

const NAME_PREFIX = /^[~&@%+]+/;
const OP_PREFIX = /^[~&@]/;
const HISTSERV = 'HistServ';

function updateChannels(
	fn: (ch: ChannelState) => ChannelState | null,
): string[] {
	const touched: string[] = [];
	const channels = new Map($channels.get());
	for (const [name, ch] of channels) {
		const next = fn(ch);
		if (next && next !== ch) {
			channels.set(name, next);
			touched.push(name);
		}
	}
	if (touched.length > 0) $channels.set(channels);
	return touched;
}

/** The ws-worker's stamp on a frame, the same in every tab that receives it. */
export interface FrameStamp {
	id: string;
	ts: number;
}

export function handleIncoming(
	raw: string,
	handlers: IncomingHandlers = {},
	frame?: FrameStamp,
): void {
	const lines = raw.split('\r\n').filter(Boolean);
	let lineNo = 0;

	for (const line of lines) {
		lineNo++;
		if (line.startsWith('PING')) {
			handlers.onPing?.(line.slice(5));
			continue;
		}

		const parsed = parseIrcLine(line);
		if (!parsed) continue;
		const tags = parsed.tags ?? {};
		const time = tags.time ? Date.parse(tags.time) : NaN;
		const stamp = () => ({
			id: tags.msgid || (frame ? `${frame.id}:${lineNo}` : makeId()),
			timestamp: Number.isFinite(time) ? time : (frame?.ts ?? Date.now()),
			...(tags.msgid ? { msgid: tags.msgid } : {}),
		});
		const batch = tags.batch ? batches.get(tags.batch) : undefined;

		switch (parsed.command) {
			case 'PING':
				handlers.onPing?.(parsed.trailing ?? parsed.params[0] ?? '');
				break;
			case 'CAP': {
				const sub = (parsed.params[1] ?? '').toUpperCase();
				const names = (parsed.trailing ?? '').split(' ').filter(Boolean);
				if (sub === 'ACK') {
					const next = new Set($caps.get());
					for (const n of names) {
						if (n.startsWith('-')) next.delete(n.slice(1));
						else next.add(n);
					}
					$caps.set(next);
				} else if (sub === 'LIST') {
					$caps.set(new Set(names));
				} else break;
				handlers.onCaps?.($caps.get());
				break;
			}
			case 'BATCH': {
				const ref = parsed.params[0] ?? '';
				if (ref.startsWith('+')) {
					if (parsed.params[1] === 'chathistory') {
						batches.set(ref.slice(1), {
							channel: parsed.params[2] ?? '',
							messages: [],
						});
					}
				} else if (ref.startsWith('-')) {
					const done = batches.get(ref.slice(1));
					batches.delete(ref.slice(1));
					if (done && done.messages.length > 0) {
						seedHistory(done.channel, done.messages);
						handlers.onHistory?.(done.channel, done.messages);
					}
				}
				break;
			}
			case 'TAGMSG': {
				const channel = parsed.params[0] ?? '';
				const state = tags['+typing'];
				if (!state || parsed.nick === $nick.get()) break;
				setTyping(
					channel,
					parsed.nick,
					state === 'active' ? Date.now() + TYPING_ACTIVE_MS : 0,
				);
				break;
			}
			case 'PRIVMSG':
			case 'NOTICE': {
				const channel = parsed.params[0] ?? '';
				// Ergo replays joins as HistServ lines; the live feed already
				// shows joins for the session, and old ones are only noise.
				if (batch && parsed.nick === HISTSERV) break;
				const decoded = decodeIrcTrailing(
					parsed.command,
					parsed.trailing ?? '',
					parsed.nick,
					channel,
				);
				const msg: ChatMessage = {
					...stamp(),
					nick: decoded.sender,
					content: decoded.content,
					channel,
					type: decoded.type,
					...(decoded.platform ? { platform: decoded.platform } : {}),
					...(decoded.eventTag ? { eventTag: decoded.eventTag } : {}),
					...(decoded.payload ? { payload: decoded.payload } : {}),
					...(tags['+draft/reply'] ? { replyTo: tags['+draft/reply'] } : {}),
				};
				if (batch) {
					batch.messages.push(msg);
					break;
				}
				if ($typing.get()[channel]?.[parsed.nick]) {
					setTyping(channel, parsed.nick, 0);
				}
				pushMessage(msg);
				break;
			}
			case 'JOIN': {
				const channel = parsed.params[0] || parsed.trailing || '';
				const channels = new Map($channels.get());
				const ch = channels.get(channel);
				if (ch && !ch.users.includes(parsed.nick)) {
					channels.set(channel, {
						...ch,
						users: [...ch.users, parsed.nick],
					});
					$channels.set(channels);
				}
				if (parsed.nick === $nick.get()) handlers.onSelfJoin?.(channel);
				pushMessage({
					...stamp(),
					nick: parsed.nick,
					content: `${parsed.nick} joined ${channel}`,
					channel,
					type: 'join',
				});
				break;
			}
			case 'PART': {
				const channel = parsed.params[0];
				const channels = new Map($channels.get());
				const ch = channels.get(channel);
				if (ch) {
					channels.set(channel, {
						...ch,
						users: ch.users.filter((u) => u !== parsed.nick),
					});
					$channels.set(channels);
				}
				pushMessage({
					...stamp(),
					nick: parsed.nick,
					content: `${parsed.nick} left ${channel}`,
					channel,
					type: 'part',
				});
				break;
			}
			case 'QUIT': {
				const gone = parsed.nick;
				// The quit reason is free text any client sets, and the gateway
				// filters only chat lines, so it is not shown.
				const left = updateChannels((ch) =>
					ch.users.includes(gone)
						? {
								...ch,
								users: ch.users.filter((u) => u !== gone),
								ops: ch.ops?.filter((u) => u !== gone),
							}
						: null,
				);
				setAway(gone, false);
				for (const channel of left) {
					setTyping(channel, gone, 0);
					pushMessage({
						...stamp(),
						id: `${stamp().id}:${channel}`,
						nick: gone,
						content: `${gone} left`,
						channel,
						type: 'part',
					});
				}
				break;
			}
			case 'NICK': {
				const from = parsed.nick;
				const to = parsed.params[0] || parsed.trailing || '';
				if (!to) break;
				if (from === $nick.get()) $nick.set(to);
				if ($away.get().has(from)) {
					setAway(from, false);
					setAway(to, true);
				}
				const renamed = updateChannels((ch) =>
					ch.users.includes(from)
						? {
								...ch,
								users: ch.users.map((u) => (u === from ? to : u)),
								ops: ch.ops?.map((u) => (u === from ? to : u)),
							}
						: null,
				);
				for (const channel of renamed) {
					pushMessage({
						...stamp(),
						id: `${stamp().id}:${channel}`,
						nick: to,
						content: `${from} is now ${to}`,
						channel,
						type: 'system',
					});
				}
				break;
			}
			case '332': {
				const channel = parsed.params[1];
				const topic = parsed.trailing ?? '';
				const channels = new Map($channels.get());
				const ch = channels.get(channel);
				if (ch) {
					channels.set(channel, { ...ch, topic });
					$channels.set(channels);
				}
				break;
			}
			case '353': {
				const channel = parsed.params[2];
				const pending = pendingNames.get(channel) ?? { users: [], ops: [] };
				for (const entry of (parsed.trailing ?? '').split(' ')) {
					const name = entry.replace(NAME_PREFIX, '');
					if (!name) continue;
					pending.users.push(name);
					if (OP_PREFIX.test(entry)) pending.ops.push(name);
				}
				pendingNames.set(channel, pending);
				break;
			}
			case '366': {
				const channel = parsed.params[1];
				const names = pendingNames.get(channel);
				pendingNames.delete(channel);
				const channels = new Map($channels.get());
				const ch = channels.get(channel);
				if (ch && names) {
					channels.set(channel, {
						...ch,
						users: Array.from(new Set(names.users)),
						ops: names.ops,
					});
					$channels.set(channels);
					handlers.onNames?.(channel);
				}
				break;
			}
			case 'AWAY':
				setAway(parsed.nick, !!(parsed.trailing ?? parsed.params[0]));
				break;
			case '352': {
				const nick = parsed.params[5];
				const flags = parsed.params[6] ?? '';
				if (nick) setAway(nick, flags.startsWith('G'));
				break;
			}
			case '001': {
				if (parsed.params[0]) $nick.set(parsed.params[0]);
				systemMessage($activeChannel.get(), parsed.trailing ?? 'Connected');
				handlers.onWelcome?.();
				break;
			}
			default:
				break;
		}
	}
}
