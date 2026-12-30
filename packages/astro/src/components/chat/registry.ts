import type { AuthBridge } from '../../auth/AuthBridge';
import { setProfileApiBase } from '../profile/data';

/**
 * What a site must supply before the chat room can boot.
 *
 * The room needs two things only the host owns: a droid SharedWorker carrying
 * the ws-worker (window.kbve.ws), and a Supabase AuthBridge holding the
 * session. Both are built from site-local Vite `?worker&url` imports and
 * site-local project keys, neither of which can be resolved from inside a
 * published library -- so the host registers them instead of the room
 * importing them.
 */
export interface ChatHost {
	/**
	 * Boots the droid workers and the Supabase gateway. Must not resolve until
	 * `window.kbve.ws` is callable; the room connects as soon as it does.
	 * Called once, and re-entrantly safe callers should memoize their promise.
	 */
	boot: () => Promise<void>;

	/** Session source for the access token the gateway authenticates with. */
	authBridge: AuthBridge;

	/**
	 * Origin serving the profile API. `setUsername` POSTs to
	 * `${apiBase}/api/v1/profile/username`.
	 */
	apiBase?: string;

	/** Where a session with no username is sent to claim one. */
	usernameSetupUrl?: string;
}

const DEFAULT_API_BASE = 'https://kbve.com';
const DEFAULT_USERNAME_SETUP_URL = 'https://kbve.com/askama/profile';

let _host: ChatHost | null = null;
let _resolve: ((host: ChatHost) => void) | null = null;
const _ready = new Promise<ChatHost>((resolve) => {
	_resolve = resolve;
});

export function registerChatHost(host: ChatHost): void {
	_host = host;
	if (host.apiBase) setProfileApiBase(host.apiBase);
	_resolve?.(host);
	_resolve = null;
}

/**
 * Resolves once the site has registered. The room's islands hydrate in no
 * fixed order relative to the page script that registers, so callers await
 * this rather than reading the host synchronously.
 */
export function whenChatHost(): Promise<ChatHost> {
	return _ready;
}

/** Synchronous read, for callers that already awaited whenChatHost(). */
export function getChatHost(): ChatHost {
	if (!_host) {
		throw new Error(
			'No chat host registered. Call registerChatHost({ boot, authBridge }) ' +
				'from the site before mounting <AstroChatRoom />.',
		);
	}
	return _host;
}

export function getChatApiBase(): string {
	return _host?.apiBase ?? DEFAULT_API_BASE;
}

export function getUsernameSetupUrl(): string {
	return _host?.usernameSetupUrl ?? DEFAULT_USERNAME_SETUP_URL;
}
