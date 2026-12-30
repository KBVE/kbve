// The sign-in store shared with AuthBridge and the SharedWorker, read from the main thread.

import Dexie, { type Table } from 'dexie';
import { copied, isLaterRefresh, local, parseSession } from './localSession';

const OPEN_TIMEOUT_MS = 3000;
const PROBE_KEY = 'kbve:write-probe';

class AuthDB extends Dexie {
	kv!: Table<{ key: string; value: string }, string>;

	constructor() {
		super('sb-auth-v2');
		this.version(1).stores({ kv: 'key' });
	}
}

/** IndexedDB first; localStorage then memory where IndexedDB cannot be opened. */
export class SessionStorage {
	/** Sessions in use that IndexedDB does not hold. */
	private memory = new Map<string, string>();
	private opening: Promise<AuthDB | null> | null = null;
	private signingOut = false;

	/** `sessionKey` is the session's key where `auth.storageKey` renames it. */
	constructor(private readonly sessionKey?: string) {}

	private isSessionKey(key: string) {
		return key === this.sessionKey || key.endsWith('-auth-token');
	}

	private open(): Promise<AuthDB | null> {
		return (this.opening ??= this.tryOpen());
	}

	private async tryOpen(): Promise<AuthDB | null> {
		let timer: ReturnType<typeof setTimeout> | undefined;
		let db: AuthDB | null = null;
		try {
			db = new AuthDB();
			await Promise.race([
				db.open(),
				new Promise<never>((_, reject) => {
					timer = setTimeout(
						() => reject(new Error('open timed out')),
						OPEN_TIMEOUT_MS,
					);
				}),
			]);
			return db;
		} catch (err) {
			console.warn('[SessionStorage] IndexedDB unavailable:', err);
			db?.close();
			return null;
		} finally {
			clearTimeout(timer);
		}
	}

	async getItem(key: string): Promise<string | null> {
		const db = await this.open();
		if (!db) return this.memory.get(key) ?? local.get(key);
		try {
			const found = (await db.kv.get(key))?.value ?? null;
			if (!this.isSessionKey(key)) return found;
			this.memory.delete(key);
			return await this.adoptLocal(db, key, found);
		} catch (err) {
			console.error('[SessionStorage] getItem error:', err);
			return this.isSessionKey(key) ? this.unreadable(key) : null;
		}
	}

	/** Whether a worker can keep `key`'s session: IndexedDB takes writes and holds any this page reads. */
	async workerCanKeep(key: string): Promise<boolean> {
		const value = await this.getItem(key);
		const db = await this.open();
		if (!db || (value !== null && this.memory.has(key))) return false;
		try {
			await db.kv.put({ key: PROBE_KEY, value: '' });
			await db.kv.delete(PROBE_KEY);
			return true;
		} catch (err) {
			console.warn('[SessionStorage] IndexedDB refuses writes:', err);
			return false;
		}
	}

	async close(): Promise<void> {
		(await this.opening)?.close();
		this.opening = null;
	}

	/** With the store unreadable, one already copied may have been signed out of. */
	private unreadable(key: string): string | null {
		const held = this.memory.get(key);
		if (held) return held;
		const raw = local.get(key);
		if (!raw || !parseSession(raw) || copied.has(raw)) return null;
		this.memory.set(key, raw);
		return raw;
	}

	/**
	 * Copies a localStorage session in when the store has none, or holds an
	 * earlier refresh of it. Each one is considered once, so a sign-out made
	 * elsewhere cannot be undone by it.
	 */
	private async adoptLocal(
		db: AuthDB,
		key: string,
		found: string | null,
	): Promise<string | null> {
		const raw = local.get(key);
		if (!raw || !parseSession(raw)) return found;
		const later = isLaterRefresh(raw, found);
		// The store still holding that session means nobody signed out of it.
		if (copied.has(raw) && !later) return found;
		let value = found;
		if (!found || later) {
			try {
				value = await this.putUnlessHeld(db, key, raw);
			} catch (err) {
				console.warn('[SessionStorage] copy failed:', err);
				this.memory.set(key, raw);
				if (found) copied.mark(raw);
				return raw;
			}
		}
		copied.mark(raw);
		return value;
	}

	private putUnlessHeld(db: AuthDB, key: string, raw: string) {
		return db.transaction('rw', db.kv, async () => {
			const current = await db.kv.get(key);
			if (current && !isLaterRefresh(raw, current.value)) {
				return current.value;
			}
			await db.kv.put({ key, value: raw });
			return raw;
		});
	}

	/** A refresh made while the store would not open has spent the token it holds. */
	private async catchUp(key: string, value: string): Promise<void> {
		const db = await this.tryOpen();
		if (!db) return;
		try {
			await db.transaction('rw', db.kv, async () => {
				const current = (await db.kv.get(key))?.value ?? null;
				if (isLaterRefresh(value, current)) {
					await db.kv.put({ key, value });
				}
			});
		} catch (err) {
			console.warn('[SessionStorage] catch-up failed:', err);
		} finally {
			db.close();
		}
	}

	async setItem(key: string, value: string): Promise<void> {
		const db = await this.open();
		if (!db) {
			if (local.set(key, value)) this.memory.delete(key);
			else this.memory.set(key, value);
			if (this.isSessionKey(key)) void this.catchUp(key, value);
			return;
		}
		try {
			await db.kv.put({ key, value });
		} catch (err) {
			if (!(await this.keepLocally(db, key, value))) throw err;
			return;
		}
		this.memory.delete(key);
		// An older release reads localStorage, and would present a spent refresh token.
		if (local.get(key) !== null && local.set(key, value)) {
			copied.mark(value);
		}
	}

	/** Keeps a session the store refused, unless the one it holds would be read instead. */
	private async keepLocally(
		db: AuthDB,
		key: string,
		value: string,
	): Promise<boolean> {
		if (!this.isSessionKey(key)) return false;
		const held = await db.kv.get(key).then(
			(row) => row?.value ?? null,
			() => undefined,
		);
		if (held && !isLaterRefresh(value, held)) return false;
		if (!local.set(key, value)) return false;
		this.memory.set(key, value);
		// Unmarked only where no row held it, or a sign-out elsewhere could be undone.
		if (held !== null) copied.mark(value);
		return true;
	}

	/** Runs a sign-out the user asked for, which also drops the localStorage session. */
	async whileSigningOut<T>(run: () => Promise<T>): Promise<T> {
		this.signingOut = true;
		try {
			return await run();
		} finally {
			this.signingOut = false;
		}
	}

	async removeItem(key: string): Promise<void> {
		const db = await this.open();
		let removed = this.memory.get(key) ?? (db ? null : local.get(key));
		this.memory.delete(key);
		try {
			if (db) {
				removed ??= (await db.kv.get(key))?.value ?? null;
				await db.kv.delete(key);
			}
		} finally {
			this.dropLocal(key, removed);
		}
	}

	/** auth-js also removes a session whose refresh failed; another one may be live. */
	private dropLocal(key: string, removed: string | null) {
		const other = this.isSessionKey(key) ?parseSession(local.get(key)) : null;
		if (
			this.signingOut ||
			!other ||
			other.refresh_token === parseSession(removed)?.refresh_token
		) {
			local.remove(key);
		} else if (removed !== null) {
			copied.forget();
		}
	}
}
