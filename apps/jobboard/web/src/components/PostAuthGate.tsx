import { useEffect, useRef, useState } from 'react';
import { reconcileCache, ensureSessionReady } from '../lib/loginReadiness';
import { queryClient } from '../lib/queryClient';
import { useKbveSession } from '../lib/auth';
import { accessToken } from '../lib/session';
import { LoginChecklist } from './LoginChecklist';

const tokenClient = {
	auth: {
		getSession: async () => {
			const token = await accessToken();
			return { data: { session: token ? { access_token: token } : null } };
		},
	},
};

/**
 * On signing in (email links and OAuth return to /login), go to the dashboard; a
 * new account without a username goes to /login, where it picks one.
 */
export function PostAuthGate({
	pathname,
	go,
}: {
	pathname: string;
	go: (to: string) => void;
}) {
	const auth = useKbveSession();
	const goRef = useRef(go);
	useEffect(() => {
		goRef.current = go;
	});
	const wasSignedIn = useRef(auth.signedIn);
	const running = useRef(false);
	const [steps, setSteps] = useState<{
		idb: boolean;
		cookie: boolean;
	} | null>(null);

	useEffect(() => {
		if (!auth.signedIn) {
			wasSignedIn.current = false;
			return;
		}
		if (!auth.settled) return;
		const justSignedIn = !wasSignedIn.current;
		wasSignedIn.current = true;

		if (auth.needsUsername) {
			if (pathname !== '/login') goRef.current('/login');
			return;
		}

		const dest =
			pathname === '/login'
				? '/dashboard'
				: justSignedIn && pathname === '/'
					? '/dashboard'
					: null;
		if (!dest || running.current) return;

		running.current = true;
		let active = true;
		setSteps({ idb: false, cookie: false });
		void (async () => {
			const uid = auth.userId;
			if (uid && (await reconcileCache(uid)) === 'cleared') {
				queryClient.clear();
			}
			if (!active) return;
			setSteps({ idb: true, cookie: false });
			await ensureSessionReady(tokenClient);
			if (!active) return;
			setSteps({ idb: true, cookie: true });
			await new Promise((res) => setTimeout(res, 350));
			if (!active) return;
			setSteps(null);
			running.current = false;
			goRef.current(dest);
		})();
		return () => {
			active = false;
		};
	}, [auth.signedIn, auth.needsUsername, auth.settled, auth.userId, pathname]);

	if (!steps) return null;
	return (
		<LoginChecklist
			steps={[
				{ label: 'Preparing IDB', done: steps.idb },
				{ label: 'Preparing Cookie Auth', done: steps.cookie },
			]}
		/>
	);
}
