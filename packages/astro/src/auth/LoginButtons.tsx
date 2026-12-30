import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import type { AuthBridge } from './AuthBridge';
import { ALL_PROVIDERS, PROVIDERS, type OAuthProvider } from './providers';
import { onReturn } from './onReturn';
import { PROVIDER_ICONS } from '../icons';

/**
 * The OAuth sign-in buttons, once.
 *
 * astro-chuckrpg, astro-rareicon and a third site each forked this
 * component from the same commit and then diverged only in a class prefix, so
 * enabling Twitch on the auth server reached the sites that share code
 * (astro-memes, irc-web) and missed all three forks.
 *
 * Styling stays with the site: `classPrefix` builds the BEM-ish names the
 * forks already had, and `classes` replaces them outright for a site that
 * styles with utilities instead.
 */

export type LoginButtonClasses = {
	container?: string;
	button?: string;
	buttonFor?: (provider: OAuthProvider) => string;
	icon?: string;
};

export type LoginButtonsProps = {
	/** The site's bridge; the component never constructs one. */
	bridge: Pick<AuthBridge, 'signInWithOAuth'>;
	/** Which providers to offer, in order. */
	providers?: OAuthProvider[];
	/** Builds `<prefix>-auth-btn` and friends. */
	classPrefix?: string;
	/** Wins over `classPrefix` where set. */
	classes?: LoginButtonClasses;
	/**
	 * Replaces the icon entirely. A site can swap it for a spinner
	 * while the redirect is in flight, which is behaviour a class name cannot
	 * express.
	 */
	renderIcon?: (provider: OAuthProvider, isPending: boolean) => ReactNode;
	label?: (provider: OAuthProvider) => string;
	pendingLabel?: (provider: OAuthProvider) => string;
	onError?: (provider: OAuthProvider, error: unknown) => void;
};

export { ALL_PROVIDERS };

export function LoginButtons({
	bridge,
	providers = ALL_PROVIDERS,
	classPrefix = 'kbve',
	classes,
	renderIcon,
	label = (provider) => `Sign in with ${PROVIDERS[provider].label}`,
	pendingLabel = () => 'Opening portal...',
	onError,
}: LoginButtonsProps) {
	const [pending, setPending] = useState<OAuthProvider | null>(null);
	useEffect(() => onReturn(() => setPending(null)), []);

	const containerClass = classes?.container ?? `${classPrefix}-auth-buttons`;
	const iconClass = classes?.icon ?? `${classPrefix}-auth-icon`;

	const buttonClass = (provider: OAuthProvider) => {
		if (classes?.buttonFor) return classes.buttonFor(provider);
		if (classes?.button) return classes.button;
		return `${classPrefix}-auth-btn ${classPrefix}-auth-btn--${provider}`;
	};

	const handleLogin = async (provider: OAuthProvider) => {
		try {
			setPending(provider);
			await bridge.signInWithOAuth(provider);
		} catch (error) {
			// The redirect never happened, so the button has to come back.
			setPending(null);
			if (onError) onError(provider, error);
			else console.error(`${provider} sign-in error:`, error);
		}
	};

	return (
		<div className={containerClass}>
			{providers.map((provider) => {
				const Icon = PROVIDER_ICONS[provider];
				const isPending = pending === provider;

				return (
					<button
						key={provider}
						type="button"
						onClick={() => handleLogin(provider)}
						disabled={pending !== null}
						aria-busy={isPending}
						className={buttonClass(provider)}>
						{renderIcon ? (
							renderIcon(provider, isPending)
						) : (
							<Icon className={iconClass} aria-hidden="true" />
						)}
						{isPending ? pendingLabel(provider) : label(provider)}
					</button>
				);
			})}
		</div>
	);
}

export default LoginButtons;
