import { useEffect, useState } from 'react';
import {
	ALL_PROVIDERS,
	PROVIDERS,
	type OAuthProvider,
} from '@kbve/astro/auth/providers';
import { PROVIDER_ICONS } from '@kbve/astro/icons';
import { authBridge } from '@/components/auth';
import { bounceToGate, readGateRedirect, readNext } from './gateBounce';

export default function ReactAuthLogin() {
	const [isLoading, setIsLoading] = useState<OAuthProvider | null>(null);

	// Arrived here from a gated subdomain (e.g. windmill.kbve.com)? If a session
	// already exists, skip the OAuth dance and bounce straight back with a token.
	useEffect(() => {
		const redirectTo = readGateRedirect();
		if (!redirectTo) return;
		let cancelled = false;
		(async () => {
			try {
				const session = await authBridge.getSession();
				if (!cancelled && session?.access_token) {
					bounceToGate(redirectTo, session.access_token);
				}
			} catch (error) {
				console.error('Gate session check error:', error);
			}
		})();
		return () => {
			cancelled = true;
		};
	}, []);

	const signIn = async (provider: OAuthProvider) => {
		try {
			setIsLoading(provider);
			await authBridge.signInWithOAuth(
				provider,
				readGateRedirect(),
				readNext() ?? undefined,
			);
		} catch (error) {
			console.error(provider + ' sign-in error:', error);
			setIsLoading(null);
		}
	};

	return (
		<div className="auth-buttons">
			{ALL_PROVIDERS.map((provider) => {
				const Icon = PROVIDER_ICONS[provider];
				return (
					<button
						key={provider}
						type="button"
						onClick={() => signIn(provider)}
						disabled={isLoading !== null}
						className={`auth-button ${provider}`}>
						<Icon className="auth-icon" aria-hidden="true" />
						{isLoading === provider
							? 'Signing in...'
							: `Sign in with ${PROVIDERS[provider].label}`}
					</button>
				);
			})}
		</div>
	);
}
