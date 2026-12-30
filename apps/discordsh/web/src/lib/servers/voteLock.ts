import { VOTE_COOLDOWN_MS, cooldownEnd } from './voteMessage';

// The database still decides every vote. This only spares a captcha and a
// round trip for a vote this browser already knows would be refused.
const KEY = 'dsh:vote-locks';

type Locks = Record<string, number>;

function read(): Locks {
	try {
		const raw = JSON.parse(localStorage.getItem(KEY) ?? '{}') as unknown;
		return raw && typeof raw === 'object' ? (raw as Locks) : {};
	} catch {
		return {};
	}
}

function write(locks: Locks) {
	const now = Date.now();
	const live: Locks = {};
	for (const [k, until] of Object.entries(locks)) {
		if (typeof until === 'number' && until > now) live[k] = until;
	}
	try {
		localStorage.setItem(KEY, JSON.stringify(live));
	} catch {
		// Private mode or a full store: the server's answer still stands.
	}
}

const slot = (user: string, listing: string) => `${user}:${listing}`;

/** Milliseconds until this user can vote for this listing, or 0. */
export function lockedFor(user: string, listing: string): number {
	const until = read()[slot(user, listing)];
	return typeof until === 'number' ? Math.max(0, until - Date.now()) : 0;
}

/** The moment the lock opens, as the server's last vote time would read. */
export function lockedSince(user: string, listing: string): string | null {
	const left = lockedFor(user, listing);
	return left > 0
		? new Date(Date.now() + left - VOTE_COOLDOWN_MS).toISOString()
		: null;
}

export function lockVote(user: string, listing: string, until: number) {
	const locks = read();
	locks[slot(user, listing)] = Math.max(
		until,
		locks[slot(user, listing)] ?? 0,
	);
	write(locks);
}

/** After a vote counted, or a refusal that names when the next one opens. */
export function rememberVote(
	user: string,
	listing: string,
	refusal?: string | null,
) {
	const until =
		refusal === undefined
			? Date.now() + VOTE_COOLDOWN_MS
			: cooldownEnd(refusal);
	if (until !== null) lockVote(user, listing, until);
}
