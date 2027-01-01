import { useEffect, useState } from 'react';
import { $auth } from '@kbve/droid';
import { onSessionEnded } from '@kbve/droid/session-ended';
import { authBridge } from './supa';
import { loginHref } from './next';

const NOTICE = 'hm-left';
const KEPT = ['hm-profile', 'hm-username', 'hm-avatar'];
const DRAFT = 'hm-draft:';
const STORE_MS = 5_000;

/** Removes what this browser kept of the mailbox; true when an unsent reply went with it. */
export function forgetMail(sending = false): boolean {
	try {
		for (const key of KEPT) localStorage.removeItem(key);
		const drafts = Object.keys(sessionStorage).filter((key) => key.startsWith(DRAFT));
		for (const key of drafts) sessionStorage.removeItem(key);
		const unsent = sending || drafts.length > 0;
		if (unsent) sessionStorage.setItem(NOTICE, 'draft');
		return unsent;
	} catch {
		return false;
	}
}

/** What the sign-in page has to say to a tab that was signed out, once. */
export function takeNotice(): string | null {
	try {
		const left = sessionStorage.getItem(NOTICE);
		sessionStorage.removeItem(NOTICE);
		if (!left) return null;
		return left === 'draft'
			? 'You were signed out, so the reply you were writing was removed from this tab. If you had just pressed Send, look under Sent once you are back.'
			: 'You were signed out.';
	} catch {
		return null;
	}
}

/** Rejects, and forgets nothing, when the store cannot be read. */
export async function forgetIfSignedOut(): Promise<void> {
	if ((await authBridge.storedUserId()) === null) forgetMail();
}

function watch(leave: () => void): () => void {
	const app = document.querySelector<HTMLElement>('.hm-app');
	let shown: string | null = null;
	let live = true;
	const go = () => {
		if (!live) return;
		live = false;
		const box = app?.querySelector<HTMLTextAreaElement>('[data-draft]');
		if (!forgetMail(Boolean(box?.readOnly && box.value.trim()))) {
			try {
				sessionStorage.setItem(NOTICE, 'plain');
			} catch {
				// storage blocked; the sign-in page says nothing
			}
		}
		app?.replaceChildren();
		leave();
	};
	// A session still stored means a lost network or a slow renewal, unless it is somebody else's.
	const check = async () => {
		try {
			const stored = await authBridge.storedUserId();
			if (stored === null || (shown && stored !== shown)) go();
		} catch {
			// a store that cannot be read says nothing about a sign-out
		}
	};
	const stop = $auth.subscribe(({ tone, id }) => {
		if (tone === 'anon' && shown) void check();
		if (tone !== 'auth' || !id) return;
		if (shown && id !== shown) go();
		else shown = id;
	});
	// Without a worker nothing else tells this tab.
	onSessionEnded(() => void (shown && check()));
	// A tab that slept may have missed the sign-out and the next sign-in.
	const seen = () => void (shown && document.visibilityState === 'visible' && check());
	document.addEventListener('visibilitychange', seen);
	// Hidden on the way out, so the back button never shows it before the check.
	const away = (e: PageTransitionEvent) => {
		if (e.persisted && app) app.style.display = 'none';
	};
	const back = async (e: PageTransitionEvent) => {
		if (!e.persisted) return;
		if (shown || $auth.get().tone !== 'anon') {
			const stuck = setTimeout(() => location.reload(), STORE_MS);
			await check();
			clearTimeout(stuck);
		}
		if (live && app) app.style.display = '';
	};
	addEventListener('pagehide', away);
	addEventListener('pageshow', back);
	return () => {
		live = false;
		stop();
		document.removeEventListener('visibilitychange', seen);
		removeEventListener('pagehide', away);
		removeEventListener('pageshow', back);
	};
}

/** Takes the page's content off the screen at a sign-out and leaves; true from then on. */
export function useLeaveOnSignOut(): boolean {
	const [left, setLeft] = useState(false);
	useEffect(() => watch(() => setLeft(true)), []);
	// After the render that unmounts the inbox: a reply waiting to be sent asks before unload.
	useEffect(() => {
		if (left) location.replace(loginHref(location.pathname));
	}, [left]);
	return left;
}
