/// <reference lib="webworker" />
// Database worker for Supabase operations (used in worker pool)
// Uses in-memory storage — the SharedWorker is the single auth writer to IndexedDB.

import { createClient, type SupabaseClient } from '@supabase/supabase-js';
import { describeError } from './describe-error';

/** The caller's access token, sent with every data request; null is anon. */
type Authed = { token?: string | null };

type WorkerMessage =
	| { id: string; type: 'ping'; payload?: unknown }
	| {
			id: string;
			type: 'init';
			payload: {
				url: string;
				anonKey: string;
				options?: Record<string, unknown>;
			};
	  }
	| {
			id: string;
			type: 'from.select';
			payload: Authed & {
				table: string;
				columns?: string;
				match?: Record<string, unknown>;
				limit?: number;
			};
	  }
	| {
			id: string;
			type: 'from.insert';
			payload: Authed & {
				table: string;
				data: Record<string, unknown> | Record<string, unknown>[];
			};
	  }
	| {
			id: string;
			type: 'from.update';
			payload: Authed & {
				table: string;
				data: Record<string, unknown>;
				match: Record<string, unknown>;
			};
	  }
	| {
			id: string;
			type: 'from.upsert';
			payload: Authed & {
				table: string;
				data: Record<string, unknown> | Record<string, unknown>[];
			};
	  }
	| {
			id: string;
			type: 'from.delete';
			payload: Authed & { table: string; match: Record<string, unknown> };
	  }
	| {
			id: string;
			type: 'rpc';
			payload: Authed & { fn: string; args?: Record<string, unknown> };
	  };

declare const self: DedicatedWorkerGlobalScope;

let client: SupabaseClient | null = null;

// The pool never holds a session of its own: the SharedWorker owns it, and
// the strategy sends its current access token with each request. Without
// this every rpc and from.* ran as anon, whoever was signed in.
let sessionToken: string | null = null;

/**
 * In-memory storage for DB workers.
 * DB workers only need the access token to make authenticated API calls.
 * The SharedWorker is the single writer to IndexedDB (sb-auth-v2).
 */
const memoryStore = new Map<string, string>();
const memoryStorage = {
	async getItem(key: string): Promise<string | null> {
		return memoryStore.get(key) ?? null;
	},
	async setItem(key: string, value: string): Promise<void> {
		memoryStore.set(key, value);
	},
	async removeItem(key: string): Promise<void> {
		memoryStore.delete(key);
	},
};

console.log('[DB Worker] Initializing...');

// Dedicated workers receive `event.origin === ''` from their owning page;
// reject anything else to satisfy CodeQL js/missing-origin-check.
function isAllowedOrigin(event: MessageEvent): boolean {
	return event.origin === '' || event.origin === self.location.origin;
}

self.onmessage = async (e: MessageEvent<WorkerMessage>) => {
	if (!isAllowedOrigin(e)) {
		console.warn('[DB Worker] Rejected message from origin:', e.origin);
		return;
	}
	const msg = e.data;
	const { id, type, payload } = msg;

	try {
		switch (type) {
			case 'ping': {
				respond(id, { ok: true, data: 'pong' });
				break;
			}
			case 'init': {
				const { url, anonKey, options } = payload;

				const authOverrides =
					options?.['auth'] && typeof options['auth'] === 'object'
						? (options['auth'] as Record<string, unknown>)
						: {};

				client = createClient(url, anonKey, {
					...options,
					auth: {
						...authOverrides,
						storage: memoryStorage,
						storageKey: 'sb-auth-token',
						autoRefreshToken: false,
						persistSession: false,
						detectSessionInUrl: false,
					},
					// With accessToken set, supabase-js asks it for the bearer on
					// every request and falls back to the anon key when it is null.
					accessToken: async () => sessionToken,
				});

				respond(id, { ok: true, data: { session: null, user: null } });
				break;
			}
			case 'from.select': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { table, columns, match, limit } = payload;
				let query = client.from(table).select(columns || '*');
				if (match) {
					for (const [key, value] of Object.entries(match)) {
						query = query.eq(key, value);
					}
				}
				if (limit) query = query.limit(limit);
				const { data, error } = await query;
				if (error) throw error;
				respond(id, { ok: true, data });
				break;
			}
			case 'from.insert': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { table, data } = payload;
				const { data: result, error } = await client
					.from(table)
					.insert(data)
					.select();
				if (error) throw error;
				respond(id, { ok: true, data: result });
				break;
			}
			case 'from.update': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { table, data, match } = payload;
				let query = client.from(table).update(data);
				for (const [key, value] of Object.entries(match)) {
					query = query.eq(key, value);
				}
				const { data: result, error } = await query.select();
				if (error) throw error;
				respond(id, { ok: true, data: result });
				break;
			}
			case 'from.upsert': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { table, data } = payload;
				const { data: result, error } = await client
					.from(table)
					.upsert(data)
					.select();
				if (error) throw error;
				respond(id, { ok: true, data: result });
				break;
			}
			case 'from.delete': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { table, match } = payload;
				let query = client.from(table).delete();
				for (const [key, value] of Object.entries(match)) {
					query = query.eq(key, value);
				}
				const { data: result, error } = await query.select();
				if (error) throw error;
				respond(id, { ok: true, data: result });
				break;
			}
			case 'rpc': {
				if (!client) throw new Error('Client not initialized');
				sessionToken = payload.token ?? null;
				const { fn, args } = payload;
				const { data, error } = await client.rpc(fn, args || {});
				if (error) throw error;
				respond(id, { ok: true, data });
				break;
			}
			default:
				respond(id, {
					ok: false,
					error: `Unknown message type: ${type}`,
				});
		}
	} catch (err: unknown) {
		console.error('[DB Worker] Error handling %s:', String(type), err);
		respond(id, { ok: false, ...describeError(err) });
	}
};

function respond(
	id: string,
	response:
		| { ok: true; data?: unknown }
		| { ok: false; error: string; code?: string },
) {
	// JSON round-trip strips non-cloneable SDK internals (functions, circular
	// refs) that would cause DataCloneError in postMessage.
	let safe: typeof response;
	try {
		safe = JSON.parse(JSON.stringify(response));
	} catch {
		safe = { ok: false, error: 'Response contained non-serializable data' };
	}
	self.postMessage({ id, ...safe });
}

console.log('[DB Worker] Ready');
