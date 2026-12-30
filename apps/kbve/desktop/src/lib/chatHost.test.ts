import { afterEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
	session: async (): Promise<object | null> => null,
	heard: new Set<(s: object, was: object) => void>(),
	host: null as unknown,
}));
const tell = (s: object, was: object) =>
	[...h.heard].forEach((heard) => heard(s, was));
vi.mock('@/stores/auth', () => ({
	usableSession: () => h.session(),
	useAuthStore: {
		subscribe: (heard: (s: object, was: object) => void) => {
			h.heard.add(heard);
			return () => h.heard.delete(heard);
		},
	},
}));
vi.mock('@kbve/astro/components/chat', () => ({
	registerChatHost: (host: unknown) => (h.host = host),
}));

import { createWsBridge, registerDesktopChatHost } from './chatHost';

class FakeSocket {
	static OPEN = 1;
	readyState = 0;
	binaryType = 'blob';
	sent: unknown[] = [];
	onopen: (() => void) | null = null;
	onmessage: ((e: { data: unknown }) => void) | null = null;
	onerror: (() => void) | null = null;
	onclose:
		((e: { code: number; reason: string; wasClean: boolean }) => void) | null =
		null;
	open() {
		this.readyState = 1;
		this.onopen?.();
	}
	drop(code: number) {
		this.readyState = 3;
		this.onclose?.({ code, reason: '', wasClean: code === 1000 });
	}
	send(d: unknown) {
		this.sent.push(d);
	}
	close() {
		this.drop(1000);
	}
}

function harness(beat?: { every: number; wait: number }) {
	vi.stubGlobal('WebSocket', FakeSocket);
	const sockets: FakeSocket[] = [];
	const dialled: [string, string[]][] = [];
	const events: Record<string, unknown>[] = [];
	const listen = new BroadcastChannel('kbve_ws_events');
	listen.onmessage = (e) => events.push(e.data);
	const bridge = createWsBridge(
		(url, protocols) => {
			dialled.push([url, protocols]);
			const s = new FakeSocket();
			sockets.push(s);
			return s as unknown as WebSocket;
		},
		() => 0,
		undefined,
		beat,
	);
	const statuses = () =>
		events.filter((e) => e.type === 'status').map((e) => e.status);
	const settle = () => new Promise((r) => setTimeout(r, 10));
	return { bridge, sockets, dialled, events, statuses, settle, listen };
}

describe('createWsBridge', () => {
	let close: () => void = () => {};
	afterEach(() => {
		close();
		vi.unstubAllGlobals();
	});

	it('reports the socket as the ws-worker does', async () => {
		const h = harness();
		close = () => h.listen.close();
		const connected = h.bridge.connect('wss://chat.test/ws');
		h.sockets[0].open();
		await connected;
		h.sockets[0].onmessage?.({ data: 'PING :x\r\n' });
		await h.bridge.send(new Uint8Array([1]));
		await h.settle();
		expect(h.statuses()).toEqual(['connecting', 'connected']);
		expect(h.events.find((e) => e.type === 'message')).toMatchObject({
			format: 'text',
			data: 'PING :x\r\n',
		});
		expect(h.sockets[0].sent).toHaveLength(1);
		expect(await h.bridge.getStatus()).toBe('connected');
	});

	it('redials a dropped socket, and gives up after five tries', async () => {
		const h = harness();
		close = () => h.listen.close();
		const connected = h.bridge.connect('wss://chat.test/ws');
		h.sockets[0].open();
		await connected;
		for (let i = 0; i < 6; i++) {
			h.sockets[h.sockets.length - 1].drop(1006);
			await h.settle();
		}
		expect(h.sockets).toHaveLength(6);
		expect(h.statuses().at(-1)).toBe('failed');
	});

	it('offers the token usable at each dial, not the one it was given', async () => {
		const b = harness();
		close = () => b.listen.close();
		h.session = async () => ({ access_token: 'first' });
		const connected = b.bridge.connect('wss://chat.test/ws', ['kbve.chat', 'boot']);
		await b.settle();
		b.sockets[0].open();
		await connected;
		h.session = async () => ({ access_token: 'second' });
		b.sockets[0].drop(1006);
		await b.settle();
		expect(b.dialled.map(([, offer]) => offer)).toEqual([
			['kbve.chat', 'first'],
			['kbve.chat', 'second'],
		]);
	});

	it('dials only once a token is usable, and not at all if closed by then', async () => {
		const b = harness();
		close = () => b.listen.close();
		let back: (s: object) => void = () => {};
		h.session = () => new Promise((r) => (back = r));
		void b.bridge.connect('wss://chat.test/ws', ['kbve.chat', 'old']);
		await b.settle();
		expect(b.dialled).toEqual([]);
		expect(b.statuses()).toEqual(['connecting']);
		back({ access_token: 'new' });
		await b.settle();
		expect(b.dialled).toEqual([['wss://chat.test/ws', ['kbve.chat', 'new']]]);

		const c = harness();
		void c.bridge.connect('wss://chat.test/ws', ['kbve.chat', 'old']);
		await c.bridge.close();
		back({ access_token: 'late' });
		await c.settle();
		c.listen.close();
		expect(c.dialled).toEqual([]);
	});

	it('comes back from giving up when the connection does', async () => {
		const b = harness();
		close = () => b.listen.close();
		const connected = b.bridge.connect('wss://chat.test/ws');
		b.sockets[0].open();
		await connected;
		for (let i = 0; i < 6; i++) {
			b.sockets[b.sockets.length - 1].drop(1006);
			await b.settle();
		}
		expect(b.statuses().at(-1)).toBe('failed');
		tell({ waiting: false, session: {} }, { waiting: true });
		expect(b.sockets).toHaveLength(7);
		b.sockets[6].open();
		await b.settle();
		expect(b.statuses().at(-1)).toBe('connected');
	});

	it('redials a socket that stays open and answers nothing', async () => {
		const b = harness({ every: 5, wait: 5 });
		close = () => {
			b.listen.close();
			void b.bridge.close();
		};
		const connected = b.bridge.connect('wss://chat.test/ws');
		b.sockets[0].open();
		await connected;
		await vi.waitFor(() => expect(b.sockets).toHaveLength(2));
		expect(b.sockets[0].sent).toEqual(['{"type":"ping"}']);
		b.sockets[1].open();
		await b.settle();
		expect(b.statuses().slice(0, 5)).toEqual([
			'connecting',
			'connected',
			'disconnected',
			'reconnecting',
			'connected',
		]);
	});

	it('keeps a socket that answers, and keeps the answer from the room', async () => {
		const b = harness({ every: 5, wait: 200 });
		close = () => {
			b.listen.close();
			void b.bridge.close();
		};
		const connected = b.bridge.connect('wss://chat.test/ws');
		const [ws] = b.sockets;
		const send = ws.send.bind(ws);
		ws.send = (d) => {
			send(d);
			ws.onmessage?.({ data: '{"type":"pong"}' });
		};
		ws.open();
		await connected;
		await vi.waitFor(() => expect(ws.sent.length).toBeGreaterThan(3));
		expect(b.sockets).toHaveLength(1);
		expect(b.events.filter((e) => e.type === 'message')).toEqual([]);
	});

	it('asks at once when the network is back, and stops once closed', async () => {
		const b = harness({ every: 60_000, wait: 5 });
		close = () => b.listen.close();
		const connected = b.bridge.connect('wss://chat.test/ws');
		b.sockets[0].open();
		await connected;
		window.dispatchEvent(new Event('online'));
		expect(b.sockets[0].sent).toEqual(['{"type":"ping"}']);
		await b.bridge.close();
		await b.settle();
		expect(b.sockets).toHaveLength(1);
	});

	it('stays down after an idle close or a close of its own', async () => {
		const h = harness();
		close = () => h.listen.close();
		const connected = h.bridge.connect('wss://chat.test/ws');
		h.sockets[0].open();
		await connected;
		h.sockets[0].drop(4001);
		await h.settle();
		expect(h.statuses().at(-1)).toBe('idle');
		const again = h.bridge.connect('wss://chat.test/ws');
		h.sockets[1].open();
		await again;
		await h.bridge.close();
		await h.settle();
		expect(h.sockets).toHaveLength(2);
		expect(h.statuses().at(-1)).toBe('disconnected');
	});
});

it('boots the room only with a session, never as a guest', async () => {
	registerDesktopChatHost();
	const host = h.host as { boot: () => Promise<void> };
	h.session = async () => null;
	const booted = vi.fn();
	const boot = host.boot().then(booted);
	await new Promise((r) => setTimeout(r, 5));
	expect(booted).not.toHaveBeenCalled();
	h.session = async () => ({ access_token: 'x' });
	tell({ session: {} }, {});
	await boot;
	expect(booted).toHaveBeenCalled();
});
