import { registerChatHost, type ChatHost } from '@kbve/astro/components/chat';
import type { Provider } from '@kbve/tauri';
import { usableSession, useAuthStore } from '@/stores/auth';
import { onReconnect } from './waiting';

type Status =
	| 'idle'
	| 'connecting'
	| 'connected'
	| 'disconnected'
	| 'reconnecting'
	| 'failed'
	| 'error';

const IDLE_CLOSE_CODE = 4001;
const MAX_RETRIES = 5;
/** Offered with the token after it, as `openSocket` in the room's service.ts does. */
const SIGNED_IN = 'kbve.chat';

/** The gateway answers PING with PONG itself, so neither reaches IRC. */
const PING = '{"type":"ping"}';
const PONG = '{"type":"pong"}';

/** What the room calls as `window.kbve.ws`; the site's is droid's SharedWorker. */
export interface WsBridge {
	connect(url: string, protocols?: string[]): Promise<void>;
	send(data: Uint8Array): Promise<void>;
	close(): Promise<void>;
	getStatus(): Promise<Status>;
}

/** One WebSocket in the page, reporting on `kbve_ws_events` as the ws-worker does. */
export function createWsBridge(
	open: (url: string, protocols: string[]) => WebSocket = (url, protocols) =>
		new WebSocket(url, protocols),
	delay: (attempt: number) => number = (n) =>
		Math.min(30_000, 1000 * 2 ** (n - 1)),
	token: () => Promise<string | null> = async () =>
		(await usableSession())?.access_token ?? null,
	beat = { every: 30_000, wait: 10_000 },
): WsBridge {
	const events = new BroadcastChannel('kbve_ws_events');
	let socket: WebSocket | null = null;
	let status: Status = 'idle';
	let closing = false;
	let lastUrl: string | null = null;
	let lastProtocols: string[] = [];
	let retries = 0;
	let retryTimer: ReturnType<typeof setTimeout> | null = null;
	let seq = 0;
	let turn = 0;
	let beating: ReturnType<typeof setInterval> | undefined;
	let answerBy: ReturnType<typeof setTimeout> | undefined;

	const report = (next: Status, detail: Record<string, unknown> = {}) => {
		status = next;
		events.postMessage({ type: 'status', status: next, ...detail });
	};

	const retry = () => {
		if (!lastUrl) return;
		if (retries >= MAX_RETRIES) {
			report('failed');
			return;
		}
		retries++;
		report('reconnecting');
		const url = lastUrl;
		const protocols = lastProtocols;
		retryTimer = setTimeout(() => {
			retryTimer = null;
			if (!closing) void dial(url, protocols).catch(() => {});
		}, delay(retries));
	};

	const heard = () => {
		clearTimeout(answerBy);
		answerBy = undefined;
	};

	const quiet = () => {
		clearInterval(beating);
		heard();
	};

	/** A socket whose network went away can stay open for good, and never report a close. */
	const check = () => {
		const ws = socket;
		if (!ws || status !== 'connected' || answerBy !== undefined) return;
		answerBy = setTimeout(() => {
			quiet();
			ws.onmessage = ws.onerror = ws.onclose = null;
			ws.close();
			socket = null;
			report('disconnected', { reason: 'no answer from chat' });
			retry();
		}, beat.wait);
		ws.send(PING);
	};

	const dial = async (url: string, protocols: string[]): Promise<void> => {
		const mine = ++turn;
		let offer = protocols;
		if (protocols[0] === SIGNED_IN) {
			// The room keeps the token it booted with, so each dial asks for the one usable now.
			const held = await token();
			if (mine !== turn || closing) return;
			if (!held) {
				report('disconnected', { reason: 'signed out' });
				throw new Error('Sign in first');
			}
			offer = [SIGNED_IN, held];
		}
		return new Promise<void>((resolve, reject) => {
			const ws = open(url, offer);
			ws.binaryType = 'arraybuffer';
			socket = ws;
			ws.onopen = () => {
				retries = 0;
				report('connected');
				quiet();
				beating = setInterval(check, beat.every);
				resolve();
			};
			ws.onmessage = (e) => {
				heard();
				if (e.data === PONG) return;
				const binary = e.data instanceof ArrayBuffer;
				events.postMessage({
					type: 'message',
					format: binary ? 'binary' : 'text',
					data: binary ? new Uint8Array(e.data) : e.data,
					id: `desk-${++seq}`,
					ts: Date.now(),
				});
			};
			ws.onerror = () => reject(new Error('Chat socket failed to open'));
			ws.onclose = (e) => {
				if (socket === ws) {
					socket = null;
					quiet();
				}
				const idle = e.code === IDLE_CLOSE_CODE;
				report(idle ? 'idle' : 'disconnected', {
					code: e.code,
					reason: e.reason,
					wasClean: e.wasClean,
				});
				if (!closing && !idle && e.code !== 1000) retry();
			};
		});
	};

	const revive = () => {
		check();
		if (status !== 'failed' || closing || !lastUrl) return;
		retries = 0;
		report('reconnecting');
		void dial(lastUrl, lastProtocols).catch(() => {});
	};
	window.addEventListener('online', revive);
	onReconnect(revive);
	document.addEventListener('visibilitychange', () => {
		if (!document.hidden) check();
	});

	return {
		connect(url, protocols = []) {
			if (socket && status === 'connected') return Promise.resolve();
			closing = false;
			lastUrl = url;
			lastProtocols = protocols;
			retries = 0;
			report('connecting');
			return dial(url, protocols);
		},
		async send(data) {
			if (socket?.readyState === WebSocket.OPEN)
				socket.send(data as BufferSource);
		},
		async close() {
			closing = true;
			quiet();
			if (retryTimer) clearTimeout(retryTimer);
			retryTimer = null;
			socket?.close(1000, 'closed by user');
		},
		async getStatus() {
			return status;
		},
	};
}

/** Resolves at the next sign-in. */
function signedIn(): Promise<void> {
	return new Promise((done) => {
		const off = useAuthStore.subscribe((s) => {
			if (!s.session) return;
			off();
			done();
		});
	});
}

let registered = false;

/** Registers the desktop as the chat room's host: its socket and its session. */
export function registerDesktopChatHost(): void {
	if (registered) return;
	registered = true;
	const host: ChatHost = {
		boot: async () => {
			const w = window as unknown as { kbve?: Record<string, unknown> };
			w.kbve = { ...(w.kbve ?? {}), ws: createWsBridge() };
			// The room takes a missing session for a guest and shows its sign-in page.
			while (!(await usableSession())) await signedIn();
		},
		authBridge: {
			getSession: () => usableSession(),
			refreshSession: () => usableSession(true),
			signInWithOAuth: async (provider: string) => {
				await useAuthStore.getState().signInWith(provider as Provider);
			},
		} as unknown as ChatHost['authBridge'],
		apiBase: 'https://kbve.com',
		usernameSetupUrl: 'https://kbve.com/askama/profile',
	};
	registerChatHost(host);
}
