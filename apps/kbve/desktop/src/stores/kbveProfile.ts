import { create } from 'zustand';
import { access, useAuthStore } from './auth';
import {
	fetchKbveBalance,
	fetchKbveProfile,
	type KbveBalance,
	type KbveProfile,
} from '../lib/kbveProfile';

const CACHE_KEY = 'cache:kbve-profile';
const CACHE_TTL_MS = 5 * 60 * 1000;
const BALANCE_CACHE_KEY = 'cache:kbve-balance';
const BALANCE_CACHE_TTL_MS = 60 * 1000;

interface CacheEnvelope {
	profile: KbveProfile;
	cached_at: number;
}

interface BalanceEnvelope {
	balance: KbveBalance;
	cached_at: number;
}

function readCache(): CacheEnvelope | null {
	try {
		const raw = localStorage.getItem(CACHE_KEY);
		if (!raw) return null;
		const parsed = JSON.parse(raw) as CacheEnvelope;
		if (!parsed?.profile?.user_id) return null;
		return parsed;
	} catch {
		return null;
	}
}

function writeCache(profile: KbveProfile) {
	try {
		localStorage.setItem(
			CACHE_KEY,
			JSON.stringify({ profile, cached_at: Date.now() }),
		);
	} catch {
		// best-effort cache
	}
}

function readBalanceCache(): BalanceEnvelope | null {
	try {
		const raw = localStorage.getItem(BALANCE_CACHE_KEY);
		if (!raw) return null;
		const parsed = JSON.parse(raw) as BalanceEnvelope;
		if (!parsed?.balance?.account_id) return null;
		return parsed;
	} catch {
		return null;
	}
}

function writeBalanceCache(balance: KbveBalance) {
	try {
		localStorage.setItem(
			BALANCE_CACHE_KEY,
			JSON.stringify({ balance, cached_at: Date.now() }),
		);
	} catch {
		// best-effort cache
	}
}

/** Reads with a usable token; null without one, or when another account took over meanwhile. */
async function readAs<T>(
	read: (token: string) => Promise<T | null>,
): Promise<T | null> {
	const held = await access();
	if (held.kind !== 'held') return null;
	const got = await read(held.session.access_token);
	const now = useAuthStore.getState().session?.user.id;
	return now === held.session.user.id ? got : null;
}

interface KbveProfileStore {
	profile: KbveProfile | null;
	balance: KbveBalance | null;
	loading: boolean;
	/** Serve cache immediately, refresh from the api when stale or forced, once a token is usable. */
	load: (force?: boolean) => Promise<void>;
	loadBalance: (force?: boolean) => Promise<void>;
	clear: () => void;
}

export const useKbveProfileStore = create<KbveProfileStore>((set, get) => ({
	profile: readCache()?.profile ?? null,
	balance: readBalanceCache()?.balance ?? null,
	loading: false,

	load: async (force = false) => {
		const cached = readCache();
		if (cached && get().profile?.user_id !== cached.profile.user_id) {
			set({ profile: cached.profile });
		}
		const stale = !cached || Date.now() - cached.cached_at > CACHE_TTL_MS;
		if (!force && !stale) return;
		if (get().loading) return;

		set({ loading: true });
		try {
			const profile = await readAs(fetchKbveProfile);
			if (profile) {
				writeCache(profile);
				set({ profile });
			}
		} finally {
			set({ loading: false });
		}
	},

	loadBalance: async (force = false) => {
		const cached = readBalanceCache();
		if (cached && !get().balance) {
			set({ balance: cached.balance });
		}
		const stale =
			!cached || Date.now() - cached.cached_at > BALANCE_CACHE_TTL_MS;
		if (!force && !stale) return;

		const balance = await readAs(fetchKbveBalance);
		if (balance) {
			writeBalanceCache(balance);
			set({ balance });
		}
	},

	clear: () => {
		try {
			localStorage.removeItem(CACHE_KEY);
			localStorage.removeItem(BALANCE_CACHE_KEY);
		} catch {
			// ignore
		}
		set({ profile: null, balance: null });
	},
}));
