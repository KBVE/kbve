import { isDeadLink, newLinkHref } from '@kbve/astro/auth/confirmLink';
import { authBridge, getSupa, initSupa } from '../../lib/supa';
import { takeNext } from '../../lib/next';

function giveUp() {
	const messageEl = document.querySelector('.message');
	const subMessageEl = document.querySelector('.sub-message');
	if (messageEl) messageEl.textContent = 'Authentication failed';
	if (subMessageEl) subMessageEl.textContent = 'Taking you back to sign in…';
	setTimeout(() => location.replace('/login/'), 2000);
}

/** Turns the link or provider redirect that opened the page into a session. */
export async function finishSignIn(): Promise<void> {
	if (isDeadLink(location.hash)) return location.replace(newLinkHref('herbmail'));
	try {
		const session = await authBridge.handleCallback();
		if (!session) return giveUp();
		await initSupa();
		await getSupa().getSession();
		await new Promise((resolve) => setTimeout(resolve, 500));
		location.replace(takeNext());
	} catch (error) {
		console.error('Auth callback error:', error);
		giveUp();
	}
}
