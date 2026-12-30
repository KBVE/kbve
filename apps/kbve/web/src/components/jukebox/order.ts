import { step, type Genre, type Place } from './queue';

export type Mode = 'genre' | 'shuffle' | 'radio';

export const MODES: { value: Mode; label: string }[] = [
	{ value: 'genre', label: 'In order' },
	{ value: 'shuffle', label: 'Shuffle' },
	{ value: 'radio', label: 'Radio, every genre' },
];

const key = (p: Place) => `${p.genre}:${p.track}`;

/** What plays after what. Asked twice about one track, it gives one answer,
 * so the deck holding the next track holds the one that comes. */
export class Order {
	private history: Place[] = [];
	private ahead: { from: string; to: Place } | null = null;
	private heard = new Set<string>();

	constructor(
		private genres: Genre[],
		private mode: Mode = 'genre',
		private rand: () => number = Math.random,
	) {}

	setGenres(genres: Genre[]) {
		this.genres = genres;
		this.ahead = null;
	}

	setMode(mode: Mode) {
		this.mode = mode;
		this.ahead = null;
		this.heard.clear();
	}

	peek(at: Place): Place {
		if (this.ahead?.from === key(at)) return this.ahead.to;
		const to = this.pick(at);
		this.ahead = { from: key(at), to };
		return to;
	}

	/** Moves on, and remembers where from. */
	take(at: Place): Place {
		const to = this.peek(at);
		this.left(at);
		return to;
	}

	/** Left by hand, to a track of the listener's choosing. */
	left(at: Place) {
		this.history.push(at);
		this.heard.add(key(at));
		this.ahead = null;
	}

	back(at: Place): Place {
		this.ahead = null;
		return this.history.pop() ?? step(this.genres, at, -1);
	}

	private pick(at: Place): Place {
		if (this.mode === 'genre') return step(this.genres, at, 1);
		const scope = this.genres.flatMap((g, gi) =>
			this.mode === 'radio' || gi === at.genre
				? g.tracks.map((_, ti) => ({ genre: gi, track: ti }))
				: [],
		);
		const others = scope.filter((p) => key(p) !== key(at));
		if (!others.length) return at;
		let fresh = others.filter((p) => !this.heard.has(key(p)));
		if (!fresh.length) {
			// Every track heard: a new round, which does not open with the last one.
			this.heard.clear();
			fresh = others;
		}
		return fresh[Math.floor(this.rand() * fresh.length) % fresh.length];
	}
}
