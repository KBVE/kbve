import type { Deck, DeckState } from './deck';
import type { Source, Track } from './queue';

export type DeckMakers = Record<Source, (host: HTMLElement) => Deck>;

/** One deck of the mixer, playing each track on the player its source needs. */
export class SwitchDeck implements Deck {
	private decks: Partial<Record<Source, Deck>> = {};
	private active: Source = 'youtube';
	private listen: (state: DeckState) => void = () => {};

	/** `ready` are made at once, so a click can prime them; the rest when first asked for. */
	constructor(
		private host: HTMLElement,
		private make: DeckMakers,
		ready: Source[] = [],
	) {
		host.dataset.source = this.active;
		for (const s of ready) this.deck(s);
	}

	get source(): Source {
		return this.active;
	}

	private deck(source: Source): Deck {
		let d = this.decks[source];
		if (!d) {
			const slot = document.createElement('div');
			slot.className = 'jb-src';
			slot.dataset.source = source;
			this.host.append(slot);
			const made = this.make[source](slot);
			made.onState((s) => this.active === source && this.listen(s));
			this.decks[source] = made;
			d = made;
		}
		return d;
	}

	private get now(): Deck {
		return this.deck(this.active);
	}

	load(track: Track, play: boolean, from?: number): void {
		if (track.source !== this.active) {
			this.decks[this.active]?.pause();
			this.active = track.source;
			this.host.dataset.source = track.source;
		}
		this.now.load(track, play, from);
	}

	play(): void {
		this.now.play();
	}

	prime(): void {
		for (const d of Object.values(this.decks)) d?.prime();
	}

	pause(): void {
		this.now.pause();
	}

	seek(seconds: number): void {
		this.now.seek(seconds);
	}

	setVolume(percent: number): void {
		for (const d of Object.values(this.decks)) d?.setVolume(percent);
	}

	time(): number {
		return this.now.time();
	}

	duration(): number {
		return this.now.duration();
	}

	onState(listen: (state: DeckState) => void): void {
		this.listen = listen;
	}

	destroy(): void {
		for (const d of Object.values(this.decks)) d?.destroy();
		this.decks = {};
	}
}
