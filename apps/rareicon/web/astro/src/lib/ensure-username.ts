/**
 * Giving a signed-in player the canonical username the fleet knows them by.
 *
 * The server admits an account by the `kbve_username` claim, and the GoTrue
 * access-token hook can only sign what `profile.username` already holds. A
 * player who signs in here and has never used the rest of the stack has no row
 * there, so the claim is absent and the door names them after their email or a
 * hash of their id -- a name that is theirs on this fleet and nowhere else.
 *
 * `profile.proxy_add_username` is the RPC the stack already exposes to a signed
 * -in user for choosing one. Nothing here is privileged: the same call is
 * available to the player, the database owns format, banlist, reservations and
 * uniqueness, and a user still only ever gets one row. All this adds is picking
 * the first candidate for them, because a player who pressed "play" did not ask
 * to be handed a form.
 *
 * The claim is signed, so the token in hand can never gain it. Claiming the
 * name is half the job; the session has to be refreshed for the door to see it.
 */
import { SUPABASE_URL, SUPABASE_ANON_KEY } from '@/lib/supa';

/**
 * The `kbve_username` claim on a session token, or `''`.
 *
 * Decoded by hand rather than read off the session's user: the claim is what
 * the door reads, and a name in `user_metadata` that the hook has not signed
 * yet would say the opposite of what the server is about to answer.
 */
export function usernameClaim(token: string): string {
	try {
		const payload = token.split('.')[1];
		if (!payload) return '';
		const json = atob(payload.replace(/-/g, '+').replace(/_/g, '/'));
		const claims = JSON.parse(json) as { kbve_username?: unknown };
		return typeof claims.kbve_username === 'string'
			? claims.kbve_username.trim()
			: '';
	} catch {
		return '';
	}
}

/** What GoTrue keeps about a provider sign-in, as far as a name is concerned. */
export interface Claimant {
	sub: string;
	email?: string | null;
	metadata?: Record<string, unknown> | null;
}

/** How many names to try before leaving the player nameless for this session. */
const ATTEMPTS = 5;

/** `profile.username`'s own rule, so a candidate is not sent to be refused. */
const MAX_LEN = 63;

/** Long enough that a suffix still fits inside `MAX_LEN`. */
const BASE_LEN = 24;

function text(value: unknown): string {
	return typeof value === 'string' ? value : '';
}

/** Lowercase, `[a-z0-9_-]`, trimmed of the separators at either end. */
function sanitize(raw: string): string {
	return raw
		.toLowerCase()
		.replace(/[^a-z0-9_-]/g, '')
		.replace(/^[-_]+|[-_]+$/g, '')
		.slice(0, BASE_LEN);
}

/**
 * A name the player would recognise as theirs, in the order they would.
 *
 * The provider handle they chose, then the name they display under, then the
 * half of their address in front of the `@` -- never the whole address, which
 * is shown to other players. An id-derived name is the floor, and `xn--` is
 * reserved by the table, so a handle that sanitises to one starts again.
 */
export function candidateFrom(who: Claimant): string {
	const meta = who.metadata ?? {};
	const seeds = [
		text(meta['user_name']),
		text(meta['preferred_username']),
		text(meta['nickname']),
		text(meta['name']),
		text(meta['full_name']),
		text(who.email).split('@')[0] ?? '',
	];

	for (const seed of seeds) {
		const cleaned = sanitize(seed);
		if (cleaned.length >= 3 && !cleaned.startsWith('xn--')) return cleaned;
	}

	return fallbackFor(who.sub);
}

/** A name nothing can collide with by accident and no rule refuses. */
export function fallbackFor(sub: string): string {
	const digits = sub.replace(/[^0-9a-f]/gi, '').toLowerCase();
	return `player-${(digits.slice(0, 6) || '000000').padEnd(6, '0')}`;
}

function suffixed(base: string): string {
	const suffix = Math.floor(Math.random() * 0xffff)
		.toString(16)
		.padStart(4, '0');
	return `${base.slice(0, MAX_LEN - suffix.length - 1)}-${suffix}`;
}

/** What the database said about a candidate, in terms this module acts on. */
type Claim = 'taken' | 'refused' | 'already-named' | 'claimed' | 'error';

async function claim(
	token: string,
	username: string,
	call: typeof fetch,
): Promise<Claim> {
	const response = await call(
		`${SUPABASE_URL}/rest/v1/rpc/proxy_add_username`,
		{
			method: 'POST',
			headers: {
				apikey: SUPABASE_ANON_KEY,
				Authorization: `Bearer ${token}`,
				'Content-Type': 'application/json',
				'Content-Profile': 'profile',
			},
			body: JSON.stringify({ p_username: username }),
		},
	);

	if (response.ok) return 'claimed';

	const said = (await response.text().catch(() => '')).toLowerCase();

	// The user already has one: another tab, another device, or the site. That
	// is the state this function exists to reach, so it is not a failure.
	if (said.includes('already has a username') || said.includes('already set'))
		return 'already-named';

	// Somebody else holds this name, or holds a reservation on it. A different
	// candidate can still land.
	if (said.includes('taken') || said.includes('reserved')) return 'taken';

	// Banned, malformed, or otherwise something no suffix will rescue.
	if (said.includes('not allowed') || said.includes('may only contain'))
		return 'refused';

	return 'error';
}

export interface EnsureOptions {
	/** Injected so the retry rules can be tested without a network. */
	fetchImpl?: typeof fetch;
}

/**
 * Claim a username for this session if it has none.
 *
 * Returns true when the account holds a username by the end of the call --
 * including when it already did, and when another caller won the race. The
 * caller refreshes the session afterwards; nothing here can add a claim to a
 * token that was already signed.
 */
export async function claimUsername(
	token: string,
	who: Claimant,
	options: EnsureOptions = {},
): Promise<boolean> {
	const call = options.fetchImpl ?? fetch;
	let base = candidateFrom(who);

	for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
		const candidate = attempt === 0 ? base : suffixed(base);

		switch (await claim(token, candidate, call).catch(() => 'error' as const)) {
			case 'claimed':
			case 'already-named':
				return true;
			case 'taken':
				break;
			case 'refused':
				// Suffixing a banned word leaves it banned, so the seed goes
				// rather than the attempt.
				base = fallbackFor(who.sub);
				break;
			case 'error':
				return false;
		}
	}

	return false;
}
