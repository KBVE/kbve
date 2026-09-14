import { LoginButtons } from '@kbve/astro';
import type { OAuthProvider } from '@kbve/astro';
import {
	DiscordIcon,
	GitHubIcon,
	TwitchIcon,
} from '@kbve/astro';
import { authBridge } from '@/lib/supa';

function Spinner() {
	return (
		<span
			className="inline-block h-4 w-4 animate-spin rounded-full border-2 border-white/30 border-t-white"
			aria-hidden="true"
		/>
	);
}

const BASE =
	'flex w-full items-center justify-center gap-3 rounded-lg px-5 py-3 text-sm font-semibold text-white transition ' +
	'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-400/70 focus-visible:ring-offset-2 focus-visible:ring-offset-black ' +
	'disabled:cursor-not-allowed disabled:opacity-60 enabled:hover:-translate-y-px enabled:hover:shadow-lg';

const BRAND: Record<OAuthProvider, string> = {
	github: 'bg-[#24292e] enabled:hover:bg-[#2f363d] enabled:hover:shadow-black/40',
	discord: 'bg-[#5865f2] enabled:hover:bg-[#4752c4] enabled:hover:shadow-[#5865f2]/30',
	twitch: 'bg-[#9146ff] enabled:hover:bg-[#772ce8] enabled:hover:shadow-[#9146ff]/30',
};

const ICONS = {
	github: GitHubIcon,
	discord: DiscordIcon,
	twitch: TwitchIcon,
};

export default function ReactLoginButtons() {
	return (
		<LoginButtons
			bridge={authBridge}
			classes={{
				container: 'flex w-full flex-col gap-3',
				buttonFor: (provider) => `${BASE} ${BRAND[provider]}`,
			}}
			renderIcon={(provider, isPending) => {
				if (isPending) return <Spinner />;
				const Icon = ICONS[provider];
				return <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />;
			}}
			pendingLabel={() => 'Opening portal…'}
		/>
	);
}
