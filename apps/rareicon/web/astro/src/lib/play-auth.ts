/**
 * The sign-in half of the play page.
 *
 * What the game wants is one string: a Supabase access token, live at the
 * moment it knocks on the server's door. What a player wants is to press a
 * button. This module is both -- it owns `window.rareiconToken`, and it draws
 * the panel that fills it.
 *
 * It is a bundled module rather than an inline script because it imports the
 * auth bridge, and the bridge is what makes the token correct: Supabase
 * rotates a refresh token every time one is spent, so exactly one thing in a
 * browser may refresh a session. That thing is the bridge. A page that read
 * the stored session and refreshed it itself would revoke the session the
 * rest of the site is holding.
 */
import { authBridge } from '@/lib/supa';
import { claimUsername, usernameClaim } from '@/lib/ensure-username';
import { say } from '@/lib/play-say';
import { signOutSite } from '@kbve/astro/auth/signOutSite';
import { ALL_PROVIDERS, PROVIDERS as AUTH_PROVIDERS } from '@kbve/astro/auth/providers';

/** Where to come back to once the provider is done with the player. */
const RETURN_TO = 'ri:after-auth';

const PROVIDERS = ALL_PROVIDERS.map((id) => ({ id, label: AUTH_PROVIDERS[id].label }));

/**
 * The last session the bridge handed over.
 *
 * Held because the game asks synchronously in one of its two paths, and
 * because a token is worth having ready before the knock rather than during
 * it. `token()` still awaits the bridge, so a stale cache is a starting point
 * and never an answer.
 */
let known: {
	token: string;
	expires: number;
	name: string;
	avatar: string | null;
} | null = null;

/**
 * The first of `keys` that `meta` holds as a non-empty string.
 *
 * GoTrue types `user_metadata` as `Record<string, any>`, so every read of it is
 * a claim about what a provider sent rather than something the compiler knows.
 * Making that claim once, against a value that is checked, is the difference
 * between a typed read and four casts.
 */
function metaString(
	meta: Record<string, unknown> | undefined,
	...keys: string[]
): string | null {
	for (const key of keys) {
		const value = meta?.[key];
		if (typeof value === 'string' && value !== '') return value;
	}
	return null;
}

/** Whether a username has been claimed for this page load; see `token`. */
let claimTried = false;

/** Whether this looks signed in, without asking the network. */
const held = () => (known && known.expires * 1000 - Date.now() > 60_000 ? known : null);

/**
 * The live access token, or null for a guest.
 *
 * `getSession` refreshes when the session is close to lapsing, which is the
 * reason this is async and the reason the game awaits a promise from it.
 */
async function token(): Promise<string | null> {
	try {
		let session = await authBridge.getSession();
		if (!session?.access_token) {
			known = null;
			return null;
		}

		// The door admits an account by its `kbve_username` claim, and a player
		// who has only ever signed in here has no row for the hook to sign one
		// from. Claiming it needs a refresh to become visible, so this happens
		// before the game is handed a token rather than after it is refused.
		//
		// Once per page: the game asks for a token on every knock, and a claim
		// that could not be made is not going to be made by asking five more
		// times per reconnect.
		if (!usernameClaim(session.access_token) && !claimTried) {
			claimTried = true;
			const named = await claimUsername(session.access_token, {
				sub: session.user?.id ?? '',
				email: session.user?.email ?? null,
				metadata: session.user?.user_metadata ?? null,
			});
			if (named) {
				const refreshed = await authBridge.refreshSession();
				if (refreshed?.access_token) session = refreshed;
			}
		}

		const meta = session.user?.user_metadata;
		known = {
			token: session.access_token,
			expires: session.expires_at ?? 0,
			// The claim first: it is the name the server will call them by, and
			// the metadata copy is whatever a provider sent.
			name:
				usernameClaim(session.access_token) ||
				metaString(meta, 'username', 'full_name') ||
				session.user?.email?.split('@')[0] ||
				'signed in',
			// GoTrue normalises what a provider hands over into `avatar_url`;
			// `picture` is what some of them send it as. Kept as a string and
			// checked for its scheme when it is drawn, not here, because what
			// makes it safe is being an image URL and not who wrote it down.
			avatar: metaString(meta, 'avatar_url', 'picture'),
		};
		return known.token;
	} catch {
		// A blocked IndexedDB, a bridge that cannot start: a player with no
		// session rather than a page that will not boot.
		known = null;
		return null;
	}
}

/**
 * Says how the sign-in went, in the same panel the renderer and the socket
 * report through, so there is one place a player looks when something is off.
 */
function mark(state: 'ok' | 'warn' | 'bad', note: string) {
	const row = document.querySelector<HTMLElement>('[data-check="signin"]');
	if (!row) return;
	row.dataset['state'] = state;
	const span = row.querySelector('span');
	if (span) span.textContent = note;
}

function draw(panel: HTMLElement, session: ReturnType<typeof held>) {
	panel.replaceChildren();

	if (session) {
		const who = document.createElement('div');
		who.className = 'whoami';

		// **The avatar is cross-origin, and this page is `require-corp`.**
		//
		// Every one of these lives on the provider's CDN, so without
		// `crossorigin` it is a no-cors subresource with no CORP header and
		// the isolated document drops it on the floor. Asking for it with
		// CORS is what makes it loadable here: Discord, GitHub and Twitch all
		// answer `Access-Control-Allow-Origin: *`.
		//
		// `https` only. The value came back from a provider through a token,
		// which is to say from outside, and the one shape worth accepting is
		// the one it is being used as.
		if (session.avatar?.startsWith('https://')) {
			const face = document.createElement('img');
			face.src = session.avatar;
			face.alt = '';
			face.crossOrigin = 'anonymous';
			face.referrerPolicy = 'no-referrer';
			face.width = 40;
			face.height = 40;
			// A CDN that 404s, or one that turns out not to send the header
			// after all, leaves a name and no broken frame beside it.
			face.addEventListener('error', () => face.remove());
			who.append(face);
		}

		const name = document.createElement('span');
		name.textContent = session.name;
		who.append(name);

		const out = document.createElement('button');
		out.type = 'button';
		out.className = 'signout';
		out.textContent = say('signin.sign_out');
		out.addEventListener('click', async () => {
			out.disabled = true;
			await signOutSite(authBridge);
			known = null;
			await refresh(panel);
		});
		// Inside the row that names the player, not under it: a lone small
		// button on a line of its own was the only thing on this screen that
		// belonged to no column.
		who.append(out);
		panel.append(who);
		return;
	}

	const why = document.createElement('p');
	why.className = 'note';
	why.textContent = say('signin.guest_note');
	panel.append(why);

	const picks = document.createElement('div');
	picks.className = 'picks';
	for (const provider of PROVIDERS) {
		const button = document.createElement('button');
		button.type = 'button';
		button.dataset['value'] = provider.id;
		button.textContent = provider.label;
		button.addEventListener('click', async () => {
			// Written before the navigation, because after it this document is
			// gone and the callback has nothing else to go on.
			try {
				sessionStorage.setItem(RETURN_TO, location.pathname + location.search);
			} catch {
				// Private mode: the player lands on the site's home instead of
				// back here, which is a detour rather than a failure.
			}
			try {
				await authBridge.signInWithOAuth(provider.id);
			} catch {
				mark('bad', say('signin.did_not_start'));
			}
		});
		picks.append(button);
	}
	panel.append(picks);
}

async function refresh(panel: HTMLElement) {
	await token();
	const session = held();
	draw(panel, session);
	mark(session ? 'ok' : 'warn', session ? session.name : say('signin.guest'));
}

/**
 * The game asks for this by name -- see `net::admission` in the game crate. A
 * promise, because the honest answer sometimes requires a refresh first.
 */
declare global {
	interface Window {
		rareiconToken?: () => Promise<string | null>;
		rareiconReport?: (url: string, body: string) => Promise<void>;
		rareiconMail?: (
			method: string,
			path: string,
			body?: string | null,
		) => Promise<MailAnswer | null>;
	}
}

/** `status` 0 is a request that never reached the mail service. */
export interface MailAnswer {
	status: number;
	body: unknown;
}

/** The routes `services/mail` serves, and nothing a caller could steer elsewhere. */
const MAIL_PATH = /^\/(me|inbox|threads|friends|send|threads\/[0-9a-f-]{36}|messages\/[0-9a-f-]{36})(\?[\w=&.:+-]*)?$/;

window.rareiconToken = token;

/**
 * A report from the game, sent as the signed-in player -- see `report.rs` in
 * the game crate. A guest sends nothing: rareicon's reports are taken only
 * from somebody, which is what keeps anybody from posting fake ones. Never
 * awaited by the game, and a report that is lost costs nothing.
 */
async function report(url: string, body: string): Promise<void> {
	const signed = await token();
	if (!signed) return;
	await fetch(url, {
		method: 'POST',
		// Outlives the tab, so the window a player closes on still arrives.
		keepalive: true,
		headers: {
			'Content-Type': 'application/json',
			Authorization: `Bearer ${signed}`,
		},
		body,
	}).catch(() => undefined);
}

window.rareiconReport = report;

/**
 * The player's herbmail, for the game's letters window -- see `mail` in the
 * game crate. Every route reads as the bearer's own user, so it is sent from
 * here, where the session is, to this origin's `/mail`. Null for a guest, who
 * has no mailbox; the game keeps a session-only one for them instead.
 */
async function mail(
	method: string,
	path: string,
	body?: string | null,
): Promise<MailAnswer | null> {
	const signed = await token();
	if (!signed) return null;
	if (!MAIL_PATH.test(path) || (method !== 'GET' && method !== 'POST')) {
		return { status: 0, body: { error: 'bad_path' } };
	}
	const headers: Record<string, string> = { Authorization: `Bearer ${signed}` };
	if (body) headers['Content-Type'] = 'application/json';
	try {
		const res = await fetch(`/mail${path}`, {
			method,
			headers,
			body: body || undefined,
			cache: 'no-store',
		});
		let parsed: unknown = null;
		try {
			parsed = await res.json();
		} catch {
			// A gateway error page is not JSON; the status says enough.
		}
		return { status: res.status, body: parsed };
	} catch {
		return { status: 0, body: null };
	}
}

window.rareiconMail = mail;

/**
 * Does a session mean anything on this load?
 *
 * Two states where it does: the page is going online, or the player has chosen
 * nothing yet and the menu -- which is where the panel lives -- is in front of
 * them. The third state is the offline game, and there the boot script has
 * already said the row is not used; overwriting that with "playing as a guest"
 * would answer a question nobody asked, about a world with nobody in it.
 *
 * Read off the query string rather than off the document, and the same way the
 * boot script reads it. Asking whether the menu is showing would be asking
 * whether that script has run yet, which is a race this has no reason to enter.
 */
function relevant(): boolean {
	const query = new URLSearchParams(location.search);
	const net = query.get('net');
	if (net === '1' || net === 'local') return true;
	return !(query.has('renderer') || query.has('net') || query.has('play'));
}

/**
 * The session the gateway left in storage, if any, read without the bridge.
 *
 * Drawn first so the panel has its final shape before the menu is shown;
 * `refresh` redraws it from the live session a moment later.
 */
function remembered(): typeof known {
	try {
		const stored = JSON.parse(localStorage.getItem('sb-auth-token') || 'null');
		const user = (stored?.currentSession ?? stored)?.user;
		if (!user?.id) return null;
		const meta = user.user_metadata as Record<string, unknown> | undefined;
		return {
			token: '',
			expires: 0,
			name: metaString(meta, 'username', 'full_name') || user.email?.split('@')[0] || 'signed in',
			avatar: metaString(meta, 'avatar_url', 'picture'),
		};
	} catch {
		return null;
	}
}

const panel = document.getElementById('signin-panel');
if (panel && relevant()) {
	draw(panel, remembered());
	void refresh(panel);
}
