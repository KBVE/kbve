import type { Deck, DeckState } from './deck';
import type { Track } from './queue';

let quiet: string | null = null;

/** A tenth of a second of silence, made once, as a WAV. */
function silence(): string {
	if (quiet) return quiet;
	const n = 800;
	const v = new DataView(new ArrayBuffer(44 + n * 2));
	const tag = (at: number, s: string) =>
		[...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
	tag(0, 'RIFF');
	v.setUint32(4, 36 + n * 2, true);
	tag(8, 'WAVE');
	tag(12, 'fmt ');
	v.setUint32(16, 16, true);
	v.setUint16(20, 1, true);
	v.setUint16(22, 1, true);
	v.setUint32(24, 8000, true);
	v.setUint32(28, 16000, true);
	v.setUint16(32, 2, true);
	v.setUint16(34, 16, true);
	tag(36, 'data');
	v.setUint32(40, n * 2, true);
	return (quiet = URL.createObjectURL(
		new Blob([v.buffer], { type: 'audio/wav' }),
	));
}

/** An audio file the browser plays itself, reached through a URL resolved per track. */
export class MediaDeck implements Deck {
	readonly source = 'reel' as const;
	readonly el: HTMLAudioElement;
	private listen: (state: DeckState) => void = () => {};
	private asked = 0;

	constructor(
		host: HTMLElement,
		volume: number,
		private resolve: (id: string) => Promise<string>,
	) {
		// Audio, not video: WebKit pauses a video started without a click while it is unseen, as the incoming deck is when its fade begins.
		const el = document.createElement('audio');
		el.preload = 'auto';
		el.volume = volume / 100;
		const on = (e: string, s: DeckState) =>
			el.addEventListener(e, () => this.listen(s));
		on('playing', 'playing');
		on('pause', 'paused');
		on('waiting', 'loading');
		on('ended', 'ended');
		on('error', 'error');
		host.append(el);
		this.el = el;
	}

	load(track: Track, play: boolean, from = 0): void {
		const n = ++this.asked;
		this.listen('loading');
		this.resolve(track.id).then(
			(src) => {
				if (n !== this.asked) return;
				const el = this.el;
				el.src = src;
				if (from > 0)
					el.addEventListener('loadedmetadata', () => (el.currentTime = from), {
						once: true,
					});
				if (play) this.play();
				else el.load();
			},
			() => n === this.asked && this.listen('error'),
		);
	}

	play(): void {
		this.el.play().catch((e: unknown) => {
			if (
				(e as Error)?.name !== 'AbortError' &&
				(e as Error)?.name !== 'NotAllowedError'
			)
				this.listen('error');
		});
	}

	/** WebKit lets an element play later without a click only once a click has
	 * played it something, so an empty one plays a moment of silence. */
	prime(): void {
		const el = this.el;
		if (el.getAttribute('src')) {
			el.play().catch(() => {});
			el.pause();
			return;
		}
		const quiet = silence();
		el.src = quiet;
		el.play().then(
			() => el.src === quiet && el.pause(),
			() => {},
		);
	}

	pause(): void {
		this.el.pause();
	}

	seek(seconds: number): void {
		this.el.currentTime = seconds;
	}

	setVolume(percent: number): void {
		this.el.volume = Math.max(0, Math.min(1, percent / 100));
	}

	time(): number {
		return this.el.currentTime || 0;
	}

	duration(): number {
		const d = this.el.duration;
		return Number.isFinite(d) ? d : 0;
	}

	onState(listen: (state: DeckState) => void): void {
		this.listen = listen;
	}

	destroy(): void {
		this.asked++;
		this.el.removeAttribute('src');
		this.el.load();
		this.el.remove();
	}
}
