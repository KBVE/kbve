import { atom, computed } from 'nanostores';

export type TwitchTheme = 'dark' | 'light' | 'auto';

export type TwitchEmbedType = 'stream' | 'chat' | 'both';

export interface TwitchEmbedConfig {
	channel: string;
	type?: TwitchEmbedType;
	theme?: TwitchTheme;
	width?: number | string;
	height?: number | string;
	parent?: string[];
	autoplay?: boolean;
	muted?: boolean;
	allowFullscreen?: boolean;
	layout?: 'video' | 'video-with-chat';
	chatMode?: 'mobile' | 'popout';
}

class TwitchService {
	public readonly isLoadingAtom = atom<boolean>(false);

	public readonly errorAtom = atom<string | null>(null);

	public readonly channelAtom = atom<string>('');

	public readonly embedTypeAtom = atom<TwitchEmbedType>('both');

	public readonly themeAtom = atom<TwitchTheme>('auto');

	public readonly isOnlineAtom = atom<boolean | null>(null);

	public readonly chatEnabledAtom = atom<boolean>(true);

	public readonly volumeAtom = atom<number>(0.5);

	public readonly mutedAtom = atom<boolean>(true);

	public readonly autoplayAtom = atom<boolean>(false);

	public readonly isFullscreenAtom = atom<boolean>(false);

	public readonly embedUrlAtom = computed(
		[this.channelAtom, this.themeAtom, this.autoplayAtom, this.mutedAtom],
		(channel, theme, autoplay, muted) => {
			if (!channel) return null;

			const resolvedTheme = this.resolveTheme(theme);
			const canAutoplay = autoplay && muted;

			const parents = this.getParentDomains();

			const params = new URLSearchParams({
				channel: channel,
				theme: resolvedTheme,
				muted: muted ? 'true' : 'false',
				autoplay: canAutoplay ? 'true' : 'false',
				allowfullscreen: 'true',
			});

			parents.forEach((parent) => {
				params.append('parent', parent);
			});

			return `https://player.twitch.tv/?${params.toString()}`;
		},
	);

	public readonly chatUrlAtom = computed(
		[this.channelAtom, this.themeAtom],
		(channel, theme) => {
			if (!channel) return null;

			const resolvedTheme = this.resolveTheme(theme);

			const parents = this.getParentDomains();

			const params = new URLSearchParams({
				darkpopout: resolvedTheme === 'dark' ? 'true' : 'false',
			});

			parents.forEach((parent) => {
				params.append('parent', parent);
			});

			return `https://www.twitch.tv/embed/${channel}/chat?${params.toString()}`;
		},
	);

	public initialize(config: TwitchEmbedConfig): void {
		this.channelAtom.set(config.channel);
		this.embedTypeAtom.set(config.type || 'both');
		this.themeAtom.set(config.theme || 'auto');
		this.autoplayAtom.set(config.autoplay === true);
		this.mutedAtom.set(config.muted !== false);
		this.errorAtom.set(null);
		this.isLoadingAtom.set(true);
	}

	public setLoaded(): void {
		this.isLoadingAtom.set(false);
	}

	public setError(error: string): void {
		this.errorAtom.set(error);
		this.isLoadingAtom.set(false);
	}

	public toggleChat(): void {
		this.chatEnabledAtom.set(!this.chatEnabledAtom.get());
	}

	public toggleMute(): void {
		this.mutedAtom.set(!this.mutedAtom.get());
	}

	public setVolume(volume: number): void {
		const clampedVolume = Math.max(0, Math.min(1, volume));
		this.volumeAtom.set(clampedVolume);
		if (clampedVolume > 0) {
			this.mutedAtom.set(false);
		}
	}

	public toggleFullscreen(): void {
		this.isFullscreenAtom.set(!this.isFullscreenAtom.get());
	}

	private getParentDomains(): string[] {
		if (typeof window === 'undefined') {
			return ['localhost', 'kbve.com'];
		}

		const hostname = window.location.hostname;
		const parents: string[] = [hostname];

		if (hostname === 'localhost' || hostname === '127.0.0.1') {
			parents.push('localhost', '127.0.0.1');
		} else {
			const isWww = hostname.startsWith('www.');
			const baseDomain = isWww ? hostname.substring(4) : hostname;

			parents.push(baseDomain);
			if (!isWww) {
				parents.push(`www.${baseDomain}`);
			}

			if (baseDomain === 'kbve.com' || hostname.endsWith('.kbve.com')) {
				parents.push(
					'kbve.com',
					'www.kbve.com',
					'app.kbve.com',
					'dev.kbve.com',
				);
			}
		}

		return [...new Set(parents)];
	}

	private resolveTheme(theme: TwitchTheme): 'dark' | 'light' {
		if (theme === 'dark' || theme === 'light') {
			return theme;
		}

		if (typeof window !== 'undefined' && window.matchMedia) {
			return window.matchMedia('(prefers-color-scheme: dark)').matches
				? 'dark'
				: 'light';
		}

		return 'dark';
	}

	public subscribeToThemeChanges(
		callback: (theme: 'dark' | 'light') => void,
	): () => void {
		if (typeof window === 'undefined' || !window.matchMedia) {
			return () => {};
		}

		const mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
		const listener = (e: MediaQueryListEvent) => {
			if (this.themeAtom.get() === 'auto') {
				callback(e.matches ? 'dark' : 'light');
			}
		};

		if (typeof mediaQuery.addEventListener === 'function') {
			mediaQuery.addEventListener('change', listener);
			return () => mediaQuery.removeEventListener('change', listener);
		}

		if (typeof mediaQuery.addListener === 'function') {
			mediaQuery.addListener(listener);
			return () => mediaQuery.removeListener(listener);
		}

		return () => {};
	}

	public reset(): void {
		this.channelAtom.set('');
		this.embedTypeAtom.set('both');
		this.themeAtom.set('auto');
		this.isLoadingAtom.set(false);
		this.errorAtom.set(null);
		this.isOnlineAtom.set(null);
		this.chatEnabledAtom.set(true);
		this.volumeAtom.set(0.5);
		this.mutedAtom.set(true);
		this.isFullscreenAtom.set(false);
	}
}

export const twitchService = new TwitchService();

export const createInlineStyle = (
	width?: number | string,
	height?: number | string,
	aspect?: string,
): string | undefined => {
	const widthValue =
		typeof width === 'number' ? `${width}px` : width || '100%';
	const heightValue =
		typeof height === 'number' ? `${height}px` : height || '500px';

	if (aspect && aspect.trim().length > 0) {
		return `width:${widthValue};`;
	}

	return `width:${widthValue};height:${heightValue};`;
};
