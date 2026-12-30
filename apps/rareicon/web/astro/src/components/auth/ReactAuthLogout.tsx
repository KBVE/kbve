import { useEffect, useState } from 'react';
import { authBridge } from '@/lib/supa';
import { useScope, useScopeState } from '@/lib/scope';

export default function ReactAuthLogout() {
	const { anchor, root } = useScope();
	const [done, setDone] = useState(false);

	useEffect(() => {
		const handleLogout = async () => {
			// Each step is independent — failures must not block subsequent cleanup.
			try {
				await authBridge.signOut();
			} catch (err) {
				console.log('[Logout] signOut skipped:', err);
			}

			try {
				await authBridge.destroy();
			} catch (err) {
				console.warn('[Logout] destroy error:', err);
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
			setDone(true);
			setTimeout(() => {
				window.location.href = '/?_=' + Date.now();
			}, 500);
		};

		handleLogout();
	}, []);

	useScopeState(root, { state: done ? 'done' : 'busy' });

	return anchor;
}
