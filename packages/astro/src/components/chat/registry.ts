import type { AuthBridge } from '../../auth/AuthBridge';
import { setProfileApiBase } from '../profile/data';

export interface ChatHost {
	boot: () => Promise<void>;

	authBridge: AuthBridge;

	apiBase?: string;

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

export function whenChatHost(): Promise<ChatHost> {
	return _ready;
}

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
