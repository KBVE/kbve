// @vitest-environment node
import 'fake-indexeddb/auto';
import Dexie from 'dexie';
import { SIGN_OUT_DEADLINE_MS } from '@kbve/astro/auth/deadline';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { announceSessionEnded } from '@kbve/droid/session-ended';
import {
	AUTH_STORAGE_KEY,
	SUPABASE_ANON_KEY,
	SUPABASE_URL,
} from '@/lib/supa-config';
import type { authBridge as Bridge } from '../components/auth/AuthBridge';

type Stored = ReturnType<typeof session>;
type Msg = { id?: string; type?: string; session?: Stored; data?: any };

const HOUR = 3600;
const encode = (claims: object) =>
	Buffer.from(JSON.stringify(claims)).toString('base64url');

function session(id: string, lifetime = HOUR) {
	const exp = Math.floor(Date.now() / 1000) + lifetime;
	return {
		access_token: `${encode({ alg: 'HS256', typ: 'JWT' })}.${encode({ session_id: id, sub: 'u1', exp })}.sig`,
		refresh_token: `${id}-${lifetime}`,
		token_type: 'bearer',
		expires_in: lifetime,
		expires_at: exp,
		user: { id: 'u1' },
	};
}

const json = (body: unknown) =>
	new Response(JSON.stringify(body), {
		headers: { 'content-type': 'application/json' },
	});

const refresh = vi.fn();
const logout = vi.fn();
let bridge: typeof Bridge;
let connect: (evt: { ports: MessagePort[] }) => void;
let tabs: MessagePort[] = [];

const bridgeStore = () => bridge['storage'];
const stored = async () =>
	JSON.parse((await bridgeStore().getItem(AUTH_STORAGE_KEY)) ?? 'null');
const store = (s: Stored) =>
	bridgeStore().setItem(AUTH_STORAGE_KEY, JSON.stringify(s));

function openTab() {
	const { port1, port2 } = new MessageChannel();
	const heard: Msg[] = [];
	port1.onmessage = ({ data }) => heard.push(data);
	connect({ ports: [port2] });
	tabs.push(port1);
	let n = 0;
	const ask = async (type: string, payload?: unknown) => {
		const id = `${type}-${n++}`;
		port1.postMessage({ id, type, payload });
		return vi.waitFor(() => {
			const answer = heard.find((m) => m.id === id);
			if (!answer) throw new Error(`no answer to ${type}`);
			return answer.data;
		});
	};
	return {
		heard,
		ask,
		init: () =>
			ask('init', { url: SUPABASE_URL, anonKey: SUPABASE_ANON_KEY }),
		auth: () =>
			heard.filter((m) => m.type === 'auth').map((m) => m.session),
	};
}

const settle = () => new Promise((done) => setTimeout(done, 100));

beforeAll(async () => {
	vi.spyOn(console, 'log').mockImplementation(() => {});
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	vi.stubGlobal('fetch', (url: string) =>
		String(url).includes('/token') ? refresh() : logout(),
	);
	vi.stubGlobal('self', globalThis);
	(globalThis as any).onconnect = null;
	await import('@kbve/droid/lib/workers/supabase-shared-worker');
	connect = (globalThis as any).onconnect;
	bridge = (await import('../components/auth/AuthBridge')).authBridge;
});

beforeEach(() => {
	refresh.mockReset().mockRejectedValue(new Error('unexpected refresh'));
	logout
		.mockReset()
		.mockImplementation(async () => new Response(null, { status: 204 }));
});

afterEach(async () => {
	vi.restoreAllMocks();
	for (const port of tabs) port.close();
	tabs = [];
	await bridgeStore().clearAll();
});

it('tells every tab on the worker that the page signed out', async () => {
	await store(session('told'));
	const [a, b] = [openTab(), openTab()];
	expect((await a.init()).session.user.id).toBe('u1');
	await b.init();
	await bridge.signOut();
	for (const tab of [a, b]) {
		await vi.waitFor(() => expect(tab.auth().at(-1)).toBeNull());
		expect((await tab.ask('getSession')).session).toBeNull();
	}
});

it(
	'tells them when the server never answered',
	async () => {
		logout.mockImplementation(() => new Promise(() => {}));
		await store(session('unanswered'));
		const tab = openTab();
		await tab.init();
		await expect(bridge.signOut()).rejects.toThrow('no answer');
		await vi.waitFor(() => expect(tab.auth().at(-1)).toBeNull());
		expect(await stored()).toBeNull();
	},
	SIGN_OUT_DEADLINE_MS + 5_000,
);

it('does not store a refresh that was answered before the sign-out', async () => {
	const old = session('race', 30);
	await store(old);

	// The worker's last look at the store before it writes what it was given:
	// auth-js checks there that nobody signed out, so the sign-out lands after.
	const db = new Dexie('any');
	db.version(1).stores({ kv: 'key' });
	// Two up: Dexie gives each database a Table class of its own.
	const table = Object.getPrototypeOf(Object.getPrototypeOf(db.table('kv')));
	const get = table.get;
	let answered = false;
	let looked = false;
	let write = () => {};
	vi.spyOn(table, 'get').mockImplementation(async function (
		this: unknown,
		...args: unknown[]
	) {
		const row = await get.apply(this, args);
		if (answered && !looked) {
			looked = true;
			await new Promise<void>((go) => (write = go));
		}
		return row;
	});
	refresh.mockImplementation(async () => {
		answered = true;
		return json(session('race'));
	});

	const tab = openTab();
	const init = tab.init();
	await vi.waitFor(() => expect(looked).toBe(true));
	await bridge.signOut();
	await vi.waitFor(() => expect(tab.auth().at(-1)).toBeNull());
	write();
	expect((await init).session).toBeNull();
	await settle();
	expect(await stored()).toBeNull();
	expect(tab.auth().filter(Boolean)).toEqual([]);
});

it('drops what the worker stored just ahead of the sign-out', async () => {
	await store(session('ahead'));
	const tab = openTab();
	announceSessionEnded('ahead');
	await vi.waitFor(() => expect(tab.auth()).toEqual([null]));
	expect(await stored()).toBeNull();
});

it('leaves the next sign-in alone, and refreshes it', async () => {
	await store(session('first'));
	const tab = openTab();
	await tab.init();
	await bridge.signOut();
	await vi.waitFor(() => expect(tab.auth().at(-1)).toBeNull());

	await store(session('second', 30));
	refresh.mockImplementation(async () => json(session('second')));
	expect((await tab.ask('getSession')).session.user.id).toBe('u1');
	expect((await stored()).refresh_token).toBe(`second-${HOUR}`);
	const before = tab.auth().length;
	announceSessionEnded('first');
	await settle();
	expect((await stored()).refresh_token).toBe(`second-${HOUR}`);
	expect(tab.auth()).toHaveLength(before);
});

it('ends nothing when an anonymous page signs out', async () => {
	const tab = openTab();
	await tab.init();
	const before = tab.auth().length;
	await bridge.signOut();
	await settle();
	expect(tab.auth()).toHaveLength(before);
});
