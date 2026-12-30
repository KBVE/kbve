// src/lib/supa.ts
// Light facade over supa-gateway.ts. Importing this must not pull supabase-js,
// the worker pool or the droid/astro barrels: pages that only need to know
// "is anyone signed in" would pay ~1.5 MB for an answer of "no".
import type { SupabaseGateway } from '@kbve/droid';
import type { SelectOptions, WebSocketStatus } from '@kbve/droid';
import {
	SUPABASE_URL,
	SUPABASE_ANON_KEY,
	loadedGateway,
} from './supa-config';
import { peekStoredSession } from './auth-peek';
import { settleAnonymous } from './auth-anon';

export { SUPABASE_URL, SUPABASE_ANON_KEY };

type GatewayModule = typeof import('./supa-gateway');
let _module: Promise<GatewayModule> | null = null;
const loadGateway = (): Promise<GatewayModule> =>
	(_module ??= import('./supa-gateway'));

/**
 * Call once early or on demand. With no stored session (and no OAuth return in
 * the URL) the visitor is anonymous without a gateway; anything the peek cannot
 * prove goes through the full boot, exactly as before.
 */
export async function initSupa(
	options?: Record<string, unknown>,
): Promise<void> {
	if (loadedGateway.current) return (await loadGateway()).initSupa(options);
	if ((await peekStoredSession()) === 'absent') {
		settleAnonymous();
		return;
	}
	return (await loadGateway()).initSupa(options);
}

// Every method forces the real boot first: whoever touches the gateway needs a
// session-capable one, and calling through before init is what the old
// getSupa() allowed only by accident.
const ready = async (): Promise<SupabaseGateway> => {
	const m = await loadGateway();
	await m.initSupa();
	return m.getSupa();
};

function lazySubscribe<A extends unknown[]>(
	subscribe: (g: SupabaseGateway, ...a: A) => () => void,
	...args: A
): () => void {
	let off: (() => void) | null = null;
	let cancelled = false;
	void ready().then((g) => {
		if (!cancelled) off = subscribe(g, ...args);
	});
	return () => {
		cancelled = true;
		off?.();
	};
}

const lazyGateway: Pick<
	SupabaseGateway,
	| 'getSession'
	| 'signInWithPassword'
	| 'signOut'
	| 'select'
	| 'insert'
	| 'update'
	| 'upsert'
	| 'delete'
	| 'rpc'
	| 'connectWebSocket'
	| 'disconnectWebSocket'
	| 'sendWebSocketMessage'
	| 'getWebSocketStatus'
	| 'on'
	| 'onWebSocketMessage'
	| 'onWebSocketStatus'
	| 'terminate'
> = {
	getSession: () => ready().then((g) => g.getSession()),
	signInWithPassword: (e, p) =>
		ready().then((g) => g.signInWithPassword(e, p)),
	signOut: () => ready().then((g) => g.signOut()),
	select: (t: string, o?: SelectOptions) =>
		ready().then((g) => g.select(t, o)),
	insert: (t, d) => ready().then((g) => g.insert(t, d)),
	update: (t, d, m) => ready().then((g) => g.update(t, d, m)),
	upsert: (t, d) => ready().then((g) => g.upsert(t, d)),
	delete: (t, m) => ready().then((g) => g.delete(t, m)),
	rpc: (f, a) => ready().then((g) => g.rpc(f, a)),
	connectWebSocket: (u) => ready().then((g) => g.connectWebSocket(u)),
	disconnectWebSocket: () => ready().then((g) => g.disconnectWebSocket()),
	sendWebSocketMessage: (d) => ready().then((g) => g.sendWebSocketMessage(d)),
	getWebSocketStatus: (): Promise<WebSocketStatus> =>
		ready().then((g) => g.getWebSocketStatus()),
	on: (e, cb) => lazySubscribe((g, ev, c) => g.on(ev, c), e, cb),
	onWebSocketMessage: (cb) =>
		lazySubscribe((g, c) => g.onWebSocketMessage(c), cb),
	onWebSocketStatus: (cb) =>
		lazySubscribe((g, c) => g.onWebSocketStatus(c), cb),
	terminate: () => {
		loadedGateway.current?.terminate();
	},
};

/** The gateway itself once loaded, otherwise a stand-in that loads it on first use. */
export function getSupa(): SupabaseGateway {
	return (loadedGateway.current ?? lazyGateway) as SupabaseGateway;
}

/** Staff flag resolution needs the astro barrel; defer it with the gateway. */
export async function resolveStaffFlag(
	gateway: SupabaseGateway,
	url: string,
	anonKey: string,
): Promise<void> {
	const { resolveStaffFlag: resolve } = await import('@kbve/astro');
	return resolve(gateway, url, anonKey);
}
