import type { Source, Track } from './queue';

export type DeckState =
	'idle' | 'loading' | 'playing' | 'paused' | 'ended' | 'error';

/** One player of one source; a mixer holds two and blends between them. */
export interface Deck {
	readonly source: Source;
	/** Loads a track, from `from` seconds, playing it at once when `play`. */
	load(track: Track, play: boolean, from?: number): void;
	play(): void;
	pause(): void;
	/** Inside a click: lets a later `play` with sound start without one, as Safari asks. */
	prime(): void;
	seek(seconds: number): void;
	setVolume(percent: number): void;
	time(): number;
	duration(): number;
	onState(listen: (state: DeckState) => void): void;
	destroy(): void;
}
