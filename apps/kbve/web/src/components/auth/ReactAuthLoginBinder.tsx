import { useEffect } from 'react';
import { bindLogin } from './authPage';

// Markup lives in AstroLogin.astro; this only attaches behaviour to it.
export default function ReactAuthLoginBinder() {
	useEffect(() => {
		const root = document.querySelector('[data-auth-login]');
		if (!root) return;
		// Not awaited: handlers attach on hydration, the bridge loads on demand.
		return bindLogin(root, () =>
			import('@/components/auth').then((m) => m.authBridge),
		);
	}, []);

	return null;
}
