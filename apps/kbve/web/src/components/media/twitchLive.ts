const EMBED = 'https://player.twitch.tv/js/embed/v1.js';
export const TWITCH_CHANNEL = 'kbve';
const FOLLOW_KEY = 'kbve:live:twitch';

interface TwitchPlayer {
	addEventListener(event: string, fn: () => void): void;
	setMuted(muted: boolean): void;
	play(): void;
	pause(): void;
}

interface TwitchEmbed {
	Player: {
		new (host: HTMLElement, options: object): TwitchPlayer;
		ONLINE: string;
		OFFLINE: string;
	};
}

type WithTwitch = Window & { Twitch?: TwitchEmbed };

let loading: Promise<TwitchEmbed> | null = null;

function loadEmbed(): Promise<TwitchEmbed> {
	const w = window as WithTwitch;
	if (w.Twitch?.Player) return Promise.resolve(w.Twitch);
	loading ??= new Promise((ok, fail) => {
		const s = document.createElement('script');
		s.src = EMBED;
		s.async = true;
		s.onload = () =>
			w.Twitch?.Player ? ok(w.Twitch) : fail(new Error('no Twitch embed'));
		s.onerror = () => {
			loading = null;
			s.remove();
			fail(new Error('Twitch embed did not load'));
		};
		document.head.append(s);
	});
	return loading;
}

export function followsTwitch(): boolean {
	try {
		return localStorage.getItem(FOLLOW_KEY) !== 'off';
	} catch {
		return true;
	}
}

export function setFollowsTwitch(on: boolean): void {
	try {
		if (on) localStorage.removeItem(FOLLOW_KEY);
		else localStorage.setItem(FOLLOW_KEY, 'off');
	} catch {
		/* storage blocked: the choice lasts for this page only */
	}
}

export interface TwitchWatch {
	setMuted(muted: boolean): void;
	stop(): void;
}

/** A muted Twitch player in `host` that reports when the channel goes live or off air. */
export function watchTwitch(
	host: HTMLElement,
	onLive: (live: boolean) => void,
	channel = TWITCH_CHANNEL,
): TwitchWatch {
	let player: TwitchPlayer | null = null;
	let gone = false;
	let muted = true;
	void loadEmbed()
		.then((T) => {
			if (gone) return;
			player = new T.Player(host, {
				channel,
				parent: [location.hostname],
				width: '100%',
				height: '100%',
				muted,
				autoplay: true,
			});
			player.addEventListener(T.Player.ONLINE, () => {
				if (gone) return;
				player?.setMuted(muted);
				player?.play();
				onLive(true);
			});
			player.addEventListener(T.Player.OFFLINE, () => {
				if (!gone) onLive(false);
			});
		})
		.catch(() => {});
	return {
		setMuted(m) {
			muted = m;
			player?.setMuted(m);
		},
		stop() {
			gone = true;
			player?.pause();
			player = null;
			host.replaceChildren();
		},
	};
}
