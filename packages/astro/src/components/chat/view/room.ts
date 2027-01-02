import {
	$authState,
	$authToken,
	$avatarUrl,
	$bootError,
	$bootReady,
	bootAuth,
	decodeJwtUsername,
	refreshAuth,
} from '../auth';
import {
	$activeChannel,
	$connectionStatus,
	$nick,
	connect,
	loadHistory,
} from '../service';
import { watch } from '../lib/dom';
import { mountAuth } from './auth';
import { mountBanner } from './banner';
import { mountComposer } from './composer';
import { mountFeed } from './feed';
import { mountHeader } from './header';
import { mountLayout } from './layout';
import { mountProfileCard } from './profile-card';
import { mountRail } from './rail';
import { mountUsers } from './users';

const ME_KEY = 'kbve-chat:me';

function rememberMe(nick: string, avatar: string): void {
	try {
		if (nick) localStorage.setItem(ME_KEY, JSON.stringify({ nick, avatar }));
		else localStorage.removeItem(ME_KEY);
	} catch {}
}

export function mountChatRoom(root: HTMLElement): void {
	const wsUrl = root.dataset.wsUrl || 'wss://chat.kbve.com/ws';

	mountLayout(root);
	mountHeader(root, wsUrl);
	mountRail(root);
	mountFeed(root);
	mountComposer(root);
	mountUsers(root);
	mountBanner(root, wsUrl);
	mountAuth(root);
	mountProfileCard(root);

	void bootAuth();

	watch([$authState, $bootError], () => {
		const state = $authState.get();
		if (state === 'loading' && !$bootError.get()) return;
		root.dataset.auth = state === 'loading' ? 'anon' : state;
		if (state === 'anon') rememberMe('', '');
	});

	watch([$authState, $authToken, $nick, $avatarUrl], () => {
		if ($authState.get() !== 'auth') return;
		const nick = $nick.get() || decodeJwtUsername($authToken.get()) || '';
		rememberMe(nick, $avatarUrl.get());
	});

	watch([$authState, $bootReady, $authToken], () => {
		const token = $authToken.get();
		if (
			$authState.get() === 'auth' &&
			$bootReady.get() &&
			token &&
			$connectionStatus.get() === 'disconnected'
		) {
			void connect(wsUrl, token);
		}
	});

	let historyAsked = false;
	watch([$bootReady], () => {
		if (!$bootReady.get() || historyAsked) return;
		historyAsked = true;
		void loadHistory($activeChannel.get());
	});

	let usernameTimer = 0;
	const pollUsername = async () => {
		if ($authState.get() !== 'no-username') return;
		const next = await refreshAuth();
		if (next === 'no-username')
			usernameTimer = window.setTimeout(pollUsername, 15_000);
	};
	$authState.subscribe((state) => {
		window.clearTimeout(usernameTimer);
		if (state === 'no-username')
			usernameTimer = window.setTimeout(pollUsername, 15_000);
	});
	document.addEventListener('visibilitychange', () => {
		if (document.visibilityState !== 'visible') return;
		if ($authState.get() !== 'no-username') return;
		window.clearTimeout(usernameTimer);
		void pollUsername();
	});
}
