import { defaultShouldDehydrateQuery, type Query } from '@tanstack/react-query';
import type {
	PersistedClient,
	Persister,
} from '@tanstack/react-query-persist-client';
import { droidStorage } from '@kbve/droid/storage';

// Droid's settings table also holds droid's own rows, so every jobboard key
// carries this prefix and a clear removes only those.
const PREFIX = 'jobboard:';
const RQ_KEY = 'rq';
// Restore holds every query until it settles, so it waits less for droid.
const RESTORE_WAIT_MS = 3_000;

export const jobboardStore = {
	async get<T>(key: string, waitMs?: number): Promise<T | null> {
		const storage = await droidStorage(waitMs);
		if (!storage) return null;
		try {
			return ((await storage.dbGet(PREFIX + key)) as T | null) ?? null;
		} catch {
			return null;
		}
	},
	async set(key: string, value: unknown): Promise<boolean> {
		const storage = await droidStorage();
		if (!storage) return false;
		try {
			await storage.dbSet(PREFIX + key, value);
			return true;
		} catch {
			return false;
		}
	},
	async remove(key: string): Promise<void> {
		await (await droidStorage())?.dbRemove(PREFIX + key).catch(() => {});
	},
	async clear(): Promise<boolean> {
		const storage = await droidStorage();
		if (!storage) return false;
		try {
			await storage.dbRemovePrefix(PREFIX);
			return true;
		} catch {
			return false;
		}
	},
};

// Gigs and applications change on pages that do not save the cache, and in the
// wallet, so a saved copy would show an old state as the current one.
const NOT_SAVED = new Set<unknown>([
	'gig',
	'gigs',
	'gig-applications',
	'my-gigs',
	'my-gig-applications',
]);

export const shouldPersist = (query: Query): boolean =>
	defaultShouldDehydrateQuery(query) && !NOT_SAVED.has(query.queryKey[0]);

export const persister: Persister = {
	async persistClient(client: PersistedClient) {
		await jobboardStore.set(RQ_KEY, client);
	},
	async restoreClient() {
		return (
			(await jobboardStore.get<PersistedClient>(RQ_KEY, RESTORE_WAIT_MS)) ??
			undefined
		);
	},
	async removeClient() {
		await jobboardStore.remove(RQ_KEY);
	},
};
