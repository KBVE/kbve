import { useEffect } from 'react';
import { setAuthStatus } from './authPage';

// Markup lives in AstroLogout.astro; this runs the sign-out and updates it.
export default function ReactAuthLogout() {
	useEffect(() => {
		const handleLogout = async () => {
			let success = true;
			let authBridge: (typeof import('@/components/auth'))['authBridge'] | null =
				null;
			try {
				({ authBridge } = await import('@/components/auth'));
			} catch (err) {
				console.warn('[Logout] bridge failed to load:', err);
				success = false;
			}

			// Each step is independent — failures must not block subsequent cleanup.
			try {
				await authBridge?.signOut();
				console.log('[Logout] AuthBridge sign-out complete');
			} catch (err) {
				console.log('[Logout] signOut skipped:', err);
			}

			try {
				await authBridge?.destroy();
				console.log('[Logout] AuthBridge destroyed');
			} catch (err) {
				console.warn('[Logout] destroy error:', err);
				success = false;
			}

			try {
				Object.keys(localStorage).forEach((key) => {
					if (key.includes('supabase') || key.includes('sb-')) {
						localStorage.removeItem(key);
					}
				});
			} catch (err) {
				console.warn('[Logout] localStorage cleanup error:', err);
			}

			// Always redirect — even if cleanup partially failed
			document
				.querySelector('[data-auth-status]')
				?.setAttribute('data-state', 'done');
			setAuthStatus({
				loading: false,
				message: success ? 'Signed out' : 'Signed out, with warnings',
				sub: 'Taking you to the home page.',
			});
			setTimeout(() => {
				window.location.href = '/?_=' + Date.now();
			}, 900);
		};

		handleLogout();
	}, []);

	return null;
}
