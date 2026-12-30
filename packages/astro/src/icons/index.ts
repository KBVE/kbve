import type { ComponentType, SVGProps } from 'react';
import type { OAuthProvider } from '../auth/providers';
import DiscordIcon from './DiscordIcon';
import GitHubIcon from './GitHubIcon';
import GoogleIcon from './GoogleIcon';
import TwitchIcon from './TwitchIcon';

export { DiscordIcon, GitHubIcon, GoogleIcon, TwitchIcon };

export const PROVIDER_ICONS: Record<OAuthProvider, ComponentType<SVGProps<SVGSVGElement>>> = {
	google: GoogleIcon,
	github: GitHubIcon,
	discord: DiscordIcon,
	twitch: TwitchIcon,
};
