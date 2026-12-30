import type { Deck, DeckState } from './deck';
import type { Track } from './queue';

interface YTPlayer {
	playVideo(): void;
	pauseVideo(): void;
	cueVideoById(o: { videoId: string; startSeconds?: number }): void;
	loadVideoById(o: { videoId: string; startSeconds?: number }): void;
	destroy(): void;
	getDuration(): number;
	getCurrentTime(): number;
	seekTo(seconds: number, allowSeekAhead: boolean): void;
	setVolume(volume: number): void;
	getVideoData?(): { title?: string };
}

interface YTNamespace {
	Player: new (
		el: HTMLElement,
		opts: {
			host?: string;
			videoId?: string;
			playerVars?: Record<string, number | string>;
			events?: {
				onReady?: () => void;
				onStateChange?: (e: { data: number }) => void;
				onError?: () => void;
			};
		},
	) => YTPlayer;
}

declare global {
	interface Window {
		YT?: YTNamespace;
		onYouTubeIframeAPIReady?: () => void;
	}
}

let api: Promise<YTNamespace> | null = null;

/** Nothing of YouTube's loads until the first track is asked for. */
export function loadYouTube(): Promise<YTNamespace> {
	return (api ??= new Promise((resolve, reject) => {
		if (window.YT?.Player) return resolve(window.YT);
		const before = window.onYouTubeIframeAPIReady;
		window.onYouTubeIframeAPIReady = () => {
			before?.();
			if (window.YT) resolve(window.YT);
		};
		const tag = document.createElement('script');
		tag.src = 'https://www.youtube.com/iframe_api';
		tag.onerror = () => {
			api = null;
			reject(new Error('YouTube did not load'));
		};
		document.head.appendChild(tag);
	}));
}

const STATE: Record<number, DeckState> = {
	[-1]: 'loading',
	0: 'ended',
	1: 'playing',
	2: 'paused',
	3: 'loading',
	5: 'idle',
};

export class YouTubeDeck implements Deck {
	readonly source = 'youtube' as const;
	private player: YTPlayer | null = null;
	private ready = false;
	private pending: (() => void)[] = [];
	private listen: (state: DeckState) => void = () => {};

	/** `controls` shows YouTube's own, for a video watched rather than played as music. */
	constructor(
		el: HTMLElement,
		volume: number,
		opts: { controls?: boolean } = {},
	) {
		void loadYouTube().then(
			(YT) => {
				this.player = new YT.Player(el, {
					host: 'https://www.youtube-nocookie.com',
					playerVars: {
						controls: opts.controls ? 1 : 0,
						rel: 0,
						playsinline: 1,
						iv_load_policy: 3,
					},
					events: {
						onReady: () => {
							this.ready = true;
							this.player?.setVolume(volume);
							for (const run of this.pending.splice(0)) run();
						},
						onStateChange: (e) => this.listen(STATE[e.data] ?? 'idle'),
						onError: () => this.listen('error'),
					},
				});
			},
			() => this.listen('error'),
		);
	}

	private when(run: (p: YTPlayer) => void): void {
		const go = () => this.player && run(this.player);
		if (this.ready) go();
		else this.pending.push(go);
	}

	load(track: Pick<Track, 'id'>, play: boolean, from = 0): void {
		this.when((p) => {
			const o = { videoId: track.id, startSeconds: from };
			if (play) p.loadVideoById(o);
			else p.cueVideoById(o);
		});
	}

	play(): void {
		this.when((p) => p.playVideo());
	}

	prime(): void {
		this.when((p) => {
			p.setVolume(0);
			p.playVideo();
			p.pauseVideo();
		});
	}

	pause(): void {
		this.when((p) => p.pauseVideo());
	}

	seek(seconds: number): void {
		this.when((p) => p.seekTo(seconds, true));
	}

	setVolume(percent: number): void {
		this.when((p) => p.setVolume(percent));
	}

	time(): number {
		return (this.ready && this.player?.getCurrentTime()) || 0;
	}

	title(): string {
		return (this.ready && this.player?.getVideoData?.().title) || '';
	}

	duration(): number {
		return (this.ready && this.player?.getDuration()) || 0;
	}

	onState(listen: (state: DeckState) => void): void {
		this.listen = listen;
	}

	destroy(): void {
		this.pending = [];
		this.player?.destroy();
		this.player = null;
	}
}
