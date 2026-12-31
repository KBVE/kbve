import type { AuthBridge } from '@kbve/astro/auth/AuthBridge';
import { PROVIDERS, type OAuthProvider } from '@kbve/astro/auth/providers';
import type { Screen } from './screens';
import { words } from './words';


/** Public: it is in every page that signs in, and gives no more than anyone may have. */
const ANON = 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';
const LONGEST = 24;
/** Those one can sign in by here. */
const BY: readonly OAuthProvider[] = ['google', 'twitch', 'discord'];

/** The name in a token, which its server vouches for. Here it is only shown. */
export function named(token: string): string | null {
	try {
		const bytes = Uint8Array.from(atob(token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));
		const { kbve_username: own, user_metadata: from } = JSON.parse(new TextDecoder().decode(bytes));
		const name = [own, from?.user_name, from?.full_name, from?.name].find((n) => typeof n === 'string' && n.trim());
		return name ? [...name.trim()].slice(0, LONGEST).join('') : null;
	} catch {
		return null;
	}
}

/** The id of whom a token is for, which the server too knows them by. */
export function holder(token: string): string | null {
	try {
		const { sub } = JSON.parse(atob(token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/')));
		return typeof sub === 'string' && sub ? sub : null;
	} catch {
		return null;
	}
}

/** A provider's page may not be shown in a frame, as a Discord Activity is. */
export const offered = (): boolean => window.top === window;

/** Whether the page has just been sent back here without anyone being signed in. */
export const refused = (url = location.href): boolean => {
	const { hash, search } = new URL(url);
	return [hash.slice(1), search].some((part) => new URLSearchParams(part).has('error_description'));
};

let bridge: Promise<AuthBridge> | null = null;
/** Comes after the title is drawn, as it is larger than all of that. */
const shared = (): Promise<AuthBridge> =>
	(bridge ??= import('@kbve/astro/auth/AuthBridge').then(({ AuthBridge }) => {
		// Only sites of ours may ask the server from a page; in development vite asks for it.
		const local = ['127.0.0.1', 'localhost'].includes(location.hostname);
		return new AuthBridge(local ? `${location.origin}/supabase` : 'https://supabase.kbve.com', ANON, location.pathname);
	}));

/** A token for whoever is signed in, or null for nobody. It is shown to the server, and lasts only so long. Rejects if they are signed in and it could not be renewed. */
export async function token(): Promise<string | null> {
	const from = await shared();
	const session = await from.getSession();
	if (!session && (await from.getSession(-Infinity))) throw new Error('the token could not be renewed');
	return session?.access_token ?? null;
}

/** Who was last found to be signed in, or null for nobody. */
export let known: string | null = null;
/** Their account's id. */
export let id: string | null = null;

/** Who is signed in, or null for nobody. Without a name they are called a member. */
export async function who(): Promise<string | null> {
	const session = await (await shared()).getSession();
	id = session && holder(session.access_token);
	return (known = session && (named(session.access_token) ?? words('account.member')));
}

const LEFT = 'psx.joining';
/** Leaves the page for the provider's. */
export const join = async (by: OAuthProvider): Promise<void> => {
	try {
		sessionStorage.setItem(LEFT, by);
	} catch {
		// They only come back to the first screen.
	}
	await (await shared()).signInWithOAuth(by);
};
/** Whether the page was last left to sign in, which is told once. */
export function returned(): boolean {
	try {
		const left = sessionStorage.getItem(LEFT) !== null;
		sessionStorage.removeItem(LEFT);
		return left;
	} catch {
		return false;
	}
}

/** Rejects if the server did not hear of it, but then too nobody is signed in here any more. */
export const part = async (): Promise<void> => {
	known = id = null;
	await (await shared()).signOut();
};

const back = () => ({ does: 'back', name: words('screens.back') });

export const joining = (note = words('account.note')): Screen => ({
	heading: words('account.join'),
	note,
	rows: [...BY.map((id) => ({ does: `join ${id}`, name: PROVIDERS[id].label })), { does: 'guest', name: words('account.guest') }, back()],
	back: 'back',
});

export const leaving = (by: OAuthProvider): Screen => ({ heading: words('account.going', { provider: PROVIDERS[by].label }), rows: [back()], back: 'back' });
