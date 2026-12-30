import { CacheDB, type CacheRecord } from './cache-db';

interface CacheBackend {
	name: string;
	get(key: string): Promise<CacheRecord | null>;
	set(rec: CacheRecord): Promise<void>;
	del(key: string): Promise<void>;
}

const PROBE_TIMEOUT_MS = 1500;

function dexieBackend(): CacheBackend | null {
	if (typeof indexedDB === 'undefined') return null;
	let db: CacheDB | null = null;
	const ensure = (): CacheDB => {
		if (!db) db = new CacheDB();
		return db;
	};
	return {
		name: 'dexie',
		async get(key) {
			return (await ensure().cache.get(key)) ?? null;
		},
		async set(rec) {
			await ensure().cache.put(rec);
		},
		async del(key) {
			await ensure().cache.delete(key);
		},
	};
}

function localStorageBackend(): CacheBackend | null {
	if (typeof localStorage === 'undefined') return null;
	const k = (key: string) => `idbc:${key}`;
	return {
		name: 'localstorage',
		async get(key) {
			const raw = localStorage.getItem(k(key));
			return raw ? (JSON.parse(raw) as CacheRecord) : null;
		},
		async set(rec) {
			try {
				localStorage.setItem(k(rec.key), JSON.stringify(rec));
			} catch {
				/* quota — skip */
			}
		},
		async del(key) {
			localStorage.removeItem(k(key));
		},
	};
}

function memoryBackend(): CacheBackend {
	const mem = new Map<string, CacheRecord>();
	return {
		name: 'memory',
		async get(key) {
			return mem.get(key) ?? null;
		},
		async set(rec) {
			mem.set(rec.key, rec);
		},
		async del(key) {
			mem.delete(key);
		},
	};
}

async function probe(backend: CacheBackend): Promise<boolean> {
	try {
		await Promise.race([
			backend.get('__probe__'),
			new Promise((_, reject) =>
				setTimeout(
					() => reject(new Error('probe timeout')),
					PROBE_TIMEOUT_MS,
				),
			),
		]);
		return true;
	} catch {
		return false;
	}
}

let _backend: Promise<CacheBackend> | null = null;

async function pickBackend(): Promise<CacheBackend> {
	const dx = dexieBackend();
	if (dx && (await probe(dx))) return dx;

	const ls = localStorageBackend();
	if (ls) return ls;

	return memoryBackend();
}

function backend(): Promise<CacheBackend> {
	if (!_backend) _backend = pickBackend();
	return _backend;
}

export async function cacheGet<T>(
	key: string,
	ttlMs: number,
): Promise<T | null> {
	try {
		const b = await backend();
		const rec = await b.get(key);
		if (!rec) return null;
		if (Date.now() - rec.ts > ttlMs) {
			void b.del(key).catch(() => {});
			return null;
		}
		return JSON.parse(rec.value) as T;
	} catch {
		return null;
	}
}

export interface Shelf {
	/** Until this old it is used and nothing is asked. */
	freshMs: number;
	/** Until this old it is used while the answer is fetched again. */
	keepMs: number;
}

/**
 * Hands `use` what is held at once, then what `load` answers if that was
 * stale. `load` giving null, or failing, leaves what is held.
 */
export async function cacheThenLoad<T>(
	key: string,
	{ freshMs, keepMs }: Shelf,
	load: () => Promise<T | null>,
	use: (value: T) => void,
): Promise<void> {
	let held: string | null = null;
	try {
		const rec = await (await backend()).get(key);
		const age = rec ? Date.now() - rec.ts : Infinity;
		if (rec && age >= 0 && age <= keepMs) {
			use(JSON.parse(rec.value) as T);
			held = rec.value;
			if (age <= freshMs) return;
		}
	} catch {
		/* no cache: the network answers */
	}
	const value = await load().catch(() => null);
	if (value === null) return;
	await cacheSet(key, value);
	if (JSON.stringify(value) !== held) use(value);
}

export async function cacheSet<T>(key: string, value: T): Promise<void> {
	try {
		const b = await backend();
		await b.set({ key, value: JSON.stringify(value), ts: Date.now() });
	} catch {
		/* best-effort cache */
	}
}

export async function cacheDel(key: string): Promise<void> {
	try {
		const b = await backend();
		await b.del(key);
	} catch {
		/* ignore */
	}
}

export async function cacheBackendName(): Promise<string> {
	return (await backend()).name;
}
