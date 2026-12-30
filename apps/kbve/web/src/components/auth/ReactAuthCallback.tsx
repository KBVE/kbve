import { useEffect } from 'react';
import { isDeadLink, newLinkHref } from '@kbve/astro/auth/confirmLink';
import { bounceToGate, readGateRedirect, readNext } from './gateBounce';
import { setAuthStatus } from './authPage';

const failed = () => {
	document
		.querySelector('[data-auth-status]')
		?.setAttribute('data-state', 'failed');
	setAuthStatus({
		loading: false,
		message: 'Sign-in did not finish',
		sub: 'Taking you back to the home page. You can try again from there.',
	});
	setTimeout(() => {
		window.location.href = '/';
	}, 2000);
};

// Markup lives in AstroCallback.astro; this runs the exchange and updates it.
export default function ReactAuthCallback() {
	useEffect(() => {
		// Capture before supabase's detectSessionInUrl rewrites the URL.
		const gateRedirect = readGateRedirect();
		const next = readNext();
		if (isDeadLink(window.location.hash)) {
			window.location.replace(newLinkHref('kbve'));
			return;
		}
		const handleCallback = async () => {
			try {
				const [{ authBridge }, { initSupa, getSupa }] =
					await Promise.all([
						import('@/components/auth'),
						import('@/lib/supa'),
					]);

				// Handle the OAuth callback — stores session in IndexedDB
				const session = await Promise.race([
					authBridge.handleCallback(),
					new Promise<null>((_, reject) =>
						setTimeout(
							() => reject(new Error('Auth callback timed out')),
							10_000,
						),
					),
				]);

				if (session) {
					// Initialize the SharedWorker so it picks up the session
					await initSupa();
					const supa = getSupa();

					// Retry getSession to bridge IDB write → worker read race.
					// The worker may not have picked up the IDB session yet.
					let workerSession = await supa
						.getSession()
						.catch(() => null);
					if (!workerSession?.session) {
						await new Promise((r) => setTimeout(r, 300));
						workerSession = await supa
							.getSession()
							.catch(() => null);
					}

					// Came from a gated subdomain? Hand the token back to its
					// gate instead of landing on the homepage.
					if (
						gateRedirect &&
						session.access_token &&
						bounceToGate(gateRedirect, session.access_token)
					) {
						return;
					}

					window.location.href = next ?? '/';
				} else {
					failed();
				}
			} catch (error) {
				console.error('Auth callback error:', error);
				failed();
			}
		};

		handleCallback();
	}, []);

	return null;
}
