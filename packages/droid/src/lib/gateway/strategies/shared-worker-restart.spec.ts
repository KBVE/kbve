import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SharedWorkerStrategy } from './SharedWorkerStrategy';

const URL_ = 'https://supabase.example.test';
const KEY = 'anon-key';

type Listener = ((e: { data: unknown }) => void) | null;

/** A tab's port that keeps working when the browser swaps the worker behind it. */
class RelayPort {
	onmessage: Listener = null;
	inner!: MessagePort;
	start() {}
	close() {
		this.inner?.close();
	}
	postMessage(msg: unknown) {
		this.inner.postMessage(msg);
	}
	attach(connect: (e: { ports: MessagePort[] }) => void) {
		this.inner?.close();
		const { port1, port2 } = new MessageChannel();
		port1.onmessage = ({ data }) => this.onmessage?.({ data });
		this.inner = port1;
		connect({ ports: [port2] });
	}
}

async function signedIn() {
	const exp = Math.floor(Date.now() / 1000) + 3600;
	const b64 = (o: object) => btoa(JSON.stringify(o)).replace(/=+$/, '');
	const session = {
		access_token: `${b64({ alg: 'HS256' })}.${b64({ sub: 'u1', exp })}.sig`,
		refresh_token: 'r1',
		token_type: 'bearer',
		expires_in: 3600,
		expires_at: exp,
		user: { id: 'u1', aud: 'authenticated' },
	};
	vi.stubGlobal(
		'fetch',
		async () =>
			new Response(JSON.stringify(session), {
				headers: { 'content-type': 'application/json' },
			}),
	);
	const s = new SharedWorkerStrategy('/shared.js', '/db.js');
	await s.init(URL_, KEY);
	await s.signInWithPassword('a@example.test', 'pw');
	return s;
}

let relays: RelayPort[] = [];
let connect: (e: { ports: MessagePort[] }) => void;

async function bootWorker() {
	vi.resetModules();
	// The script runs as a SharedWorker only where `onconnect` exists.
	(globalThis as { onconnect?: unknown }).onconnect = null;
	await import('../../workers/supabase-shared-worker');
	connect = (globalThis as unknown as { onconnect: typeof connect }).onconnect;
}

/** What Safari does to a suspended tab: a fresh worker answers the old port. */
async function restartWorker() {
	await bootWorker();
	for (const r of relays) r.attach(connect);
}

beforeEach(async () => {
	vi.spyOn(console, 'log').mockImplementation(() => {});
	vi.spyOn(console, 'error').mockImplementation(() => {});
	vi.stubGlobal('self', globalThis);
	vi.stubGlobal(
		'SharedWorker',
		class {
			port: RelayPort;
			constructor() {
				this.port = new RelayPort();
				this.port.attach(connect);
				relays.push(this.port);
			}
		},
	);
	await bootWorker();
});

afterEach(() => {
	for (const r of relays) r.close();
	relays = [];
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('SharedWorkerStrategy across a worker restart', () => {
	it('reads the session after the worker is replaced', async () => {
		const s = new SharedWorkerStrategy('/shared.js', '/db.js');
		await s.init(URL_, KEY);
		await expect(s.getSession()).resolves.toMatchObject({ session: null });

		await restartWorker();

		await expect(s.getSession()).resolves.toMatchObject({ session: null });
	});

	it('keeps the tab signed in across the restart', async () => {
		const s = await signedIn();

		await restartWorker();

		const after = await s.getSession();
		expect(after.session?.user?.id).toBe('u1');
	});

	it('reconnects the websocket the tab asked for', async () => {
		const opened: unknown[][] = [];
		vi.stubGlobal(
			'WebSocket',
			Object.assign(
				class {
					readyState = 0;
					constructor(...args: unknown[]) {
						opened.push(args);
					}
					close() {}
				},
				{ CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 },
			),
		);
		const s = await signedIn();
		await s.connectWebSocket('wss://ws.example.test');
		const token = (await s.getSession()).session?.access_token;
		expect(opened).toEqual([['wss://ws.example.test', ['kbve.chat', token]]]);

		await restartWorker();
		await s.getSession();

		await vi.waitFor(() => expect(opened).toHaveLength(2));
	});

	it('gives up on a worker that never answers', async () => {
		const s = new SharedWorkerStrategy('/shared.js', '/db.js');
		await s.init(URL_, KEY);
		relays[0].postMessage = () => {};
		vi.useFakeTimers();
		try {
			const read = s.getSession();
			vi.advanceTimersByTime(20_000);
			await expect(read).rejects.toThrow('getSession timed out');
		} finally {
			vi.useRealTimers();
		}
	});
});
