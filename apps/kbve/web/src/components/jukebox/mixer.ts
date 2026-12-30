import type { Deck, DeckState } from './deck';
import type { Mode, Order } from './order';
import { trackAt, type Genre, type Place } from './queue';

export interface Snapshot {
	place: Place;
	state: DeckState;
	front: 0 | 1;
	time: number;
	length: number;
	/** Seconds of the blend under way, 0 when none. */
	fading: number;
}

export interface MixerOptions {
	volume: number;
	/** Seconds the end of one track and the start of the next overlap; 0 cuts. */
	fade: number;
	now?: () => number;
	onChange: (s: Snapshot) => void;
}

/** A refused video is passed over after this. */
export const SKIP_MS = 1500;
/** What the Next button blends over, at most. */
export const NEXT_FADE = 3;
/** A deck that has not started by then is cut over instead. */
export const START_MS = 3000;

interface Fade {
	from: 0 | 1;
	to: 0 | 1;
	start: number;
	secs: number;
	heard: boolean;
}

/** Two decks: one plays, the other holds what comes next, and they cross at the join. */
export class Mixer {
	private place: Place = { genre: 0, track: 0 };
	private front: 0 | 1 = 0;
	private held: (string | null)[] = [null, null];
	private states: DeckState[] = ['idle', 'idle'];
	private fade: Fade | null = null;
	private refused = 0;
	private skip: ReturnType<typeof setTimeout> | null = null;
	private time = 0;
	private length = 0;
	private now: () => number;

	constructor(
		private genres: Genre[],
		private decks: [Deck, Deck],
		private order: Order,
		private opts: MixerOptions,
	) {
		this.now = opts.now ?? (() => performance.now());
		decks.forEach((d, i) => d.onState((s) => this.heard(i as 0 | 1, s)));
	}

	snapshot(): Snapshot {
		return {
			place: this.place,
			state: this.fade ? 'playing' : this.states[this.front],
			front: this.front,
			time: this.time,
			length: this.length,
			fading: this.fade?.secs ?? 0,
		};
	}

	private changed() {
		this.opts.onChange(this.snapshot());
	}

	private get back(): 0 | 1 {
		return this.front === 0 ? 1 : 0;
	}

	/** In the click that starts the music, so both decks may play with sound later. */
	begin(at: Place, from = 0) {
		const t = trackAt(this.genres, at);
		if (!t) return;
		this.place = at;
		this.time = from;
		this.states[this.front] = 'loading';
		this.held[this.front] = t.id;
		this.decks[this.front].load(t, true, from);
		this.cueNext();
		this.decks[this.back].prime();
		this.changed();
	}

	/** Straight to a track, no blend. */
	go(at: Place) {
		const t = trackAt(this.genres, at);
		if (!t) return;
		this.endFade(false);
		this.place = at;
		this.time = 0;
		this.length = 0;
		const f = this.decks[this.front];
		f.setVolume(this.opts.volume);
		this.states[this.front] = 'loading';
		this.held[this.front] = t.id;
		f.load(t, true);
		this.cueNext();
		this.changed();
	}

	next() {
		this.blend(
			this.order.take(this.place),
			Math.min(this.opts.fade || NEXT_FADE, NEXT_FADE),
		);
	}

	prev() {
		this.go(this.order.back(this.place));
	}

	/** In a click, after a start the browser refused to let play. */
	resume() {
		this.decks[this.front].play();
		this.decks[this.back].prime();
	}

	pause() {
		this.endFade(true);
		this.decks[this.front].pause();
	}

	toggle() {
		const f = this.decks[this.front];
		if (this.states[this.front] === 'playing') f.pause();
		else f.play();
	}

	seek(t: number) {
		this.decks[this.front].seek(t);
		this.time = t;
		this.changed();
	}

	setVolume(v: number) {
		this.opts.volume = v;
		if (!this.fade) this.decks[this.front].setVolume(v);
	}

	/** To a track of the listener's choosing. */
	jump(at: Place) {
		this.order.left(this.place);
		this.go(at);
	}

	setMode(mode: Mode) {
		this.order.setMode(mode);
		this.cueNext();
	}

	/** More to play from, such as reel's, arriving after the music started. */
	setGenres(genres: Genre[]) {
		this.genres = genres;
		this.order.setGenres(genres);
		this.cueNext();
	}

	setFade(secs: number) {
		this.opts.fade = secs;
	}

	/** Called a few times a second: reads the clock, starts and runs the blend. */
	tick() {
		const f = this.decks[this.front];
		const t = f.time();
		// A carried-on track reads 0 until its deck has loaded.
		if (t > 0 || this.states[this.front] !== 'loading') this.time = t;
		const n = f.duration();
		if (n > 0) this.length = n;
		if (this.fade) this.ramp();
		else if (
			this.opts.fade > 0 &&
			this.states[this.front] === 'playing' &&
			this.length > this.opts.fade * 3 &&
			this.length - this.time <= this.opts.fade
		) {
			this.blend(this.order.take(this.place), this.opts.fade);
		}
		this.changed();
	}

	destroy() {
		if (this.skip) clearTimeout(this.skip);
		this.decks.forEach((d) => d.destroy());
	}

	/** What follows waits in the back deck, loaded and silent. */
	private cueNext() {
		const t = trackAt(this.genres, this.order.peek(this.place));
		const b = this.back;
		if (!t || this.held[b] === t.id) return;
		this.states[b] = 'idle';
		this.held[b] = t.id;
		this.decks[b].load(t, false);
	}

	private blend(at: Place, secs: number) {
		const t = trackAt(this.genres, at);
		if (!t) return;
		if (this.fade || secs <= 0 || this.held[this.back] !== t.id)
			return this.go(at);
		const from = this.front;
		const to = this.back;
		this.fade = { from, to, start: this.now(), secs, heard: false };
		this.decks[to].setVolume(0);
		this.decks[to].play();
		this.front = to;
		this.place = at;
		this.time = 0;
		this.length = 0;
		this.changed();
	}

	private ramp() {
		const f = this.fade!;
		const ms = this.now() - f.start;
		if (!f.heard) {
			if (ms > START_MS) {
				// The deck behind would not start: cut to the track on the one that plays.
				const at = this.place;
				this.decks[f.to].pause();
				this.front = f.from;
				this.fade = null;
				this.held[f.to] = null;
				this.go(at);
			}
			return;
		}
		const p = Math.min(1, ms / (f.secs * 1000));
		const v = this.opts.volume;
		// Equal power: the two together sound as loud as one, all the way across.
		this.decks[f.from].setVolume(Math.round(v * Math.cos((p * Math.PI) / 2)));
		this.decks[f.to].setVolume(Math.round(v * Math.sin((p * Math.PI) / 2)));
		if (p >= 1) this.endFade(true);
	}

	private endFade(done: boolean) {
		const f = this.fade;
		if (!f) return;
		this.fade = null;
		this.decks[f.from].pause();
		this.decks[f.from].setVolume(this.opts.volume);
		this.held[f.from] = null;
		if (done) {
			this.decks[f.to].setVolume(this.opts.volume);
			this.cueNext();
		}
	}

	private heard(i: 0 | 1, s: DeckState) {
		this.states[i] = s;
		const f = this.fade;
		if (f && i === f.to && s === 'playing' && !f.heard) {
			f.heard = true;
			f.start = this.now();
		}
		if (i !== this.front) return;
		if (s === 'playing') this.refused = 0;
		if (s === 'ended' && !this.fade) this.go(this.order.take(this.place));
		if (s === 'error') {
			const n = this.genres[this.place.genre]?.tracks.length ?? 0;
			if (++this.refused < n) {
				if (this.skip) clearTimeout(this.skip);
				this.skip = setTimeout(
					() => this.go(this.order.take(this.place)),
					SKIP_MS,
				);
			}
		}
		this.changed();
	}
}
