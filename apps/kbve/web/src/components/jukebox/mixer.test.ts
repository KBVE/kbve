import { describe, expect, it, vi } from 'vitest';
import type { Deck, DeckState } from './deck';
import { Mixer, START_MS } from './mixer';
import { Order } from './order';
import type { Genre, Track } from './queue';

class FakeDeck implements Deck {
	readonly source = 'youtube' as const;
	id: string | null = null;
	volume = 100;
	at = 0;
	length = 200;
	playing = false;
	primed = false;
	log: string[] = [];
	private listen: (s: DeckState) => void = () => {};
	constructor(public autostart = true) {}
	load({ id }: Track, play: boolean, from = 0) {
		this.id = id;
		this.at = from;
		this.log.push(`${play ? 'load' : 'cue'} ${id}${from ? ` @${from}` : ''}`);
		if (play) this.start();
	}
	play() {
		this.log.push('play');
		this.start();
	}
	private start() {
		if (!this.autostart) return;
		this.playing = true;
		this.listen('playing');
	}
	pause() {
		this.playing = false;
		this.log.push('pause');
	}
	prime() {
		this.primed = true;
	}
	seek(t: number) {
		this.at = t;
	}
	setVolume(v: number) {
		this.volume = v;
	}
	time() {
		return this.at;
	}
	duration() {
		return this.length;
	}
	onState(l: (s: DeckState) => void) {
		this.listen = l;
	}
	emit(s: DeckState) {
		this.listen(s);
	}
	destroy() {}
}

const genres: Genre[] = [
	{
		slug: 'g',
		title: 'G',
		tracks: ['a', 'b', 'c'].map((id) => ({ source: 'youtube', id, title: id })),
	},
];

function rig(fade: number, backStarts = true) {
	let clock = 0;
	const a = new FakeDeck();
	const b = new FakeDeck(backStarts);
	const seen: number[] = [];
	const m = new Mixer(genres, [a, b], new Order(genres), {
		volume: 80,
		fade,
		now: () => clock,
		onChange: (s) => seen.push(s.front),
	});
	return { m, a, b, seen, at: (ms: number) => (clock = ms) };
}

describe('mixer', () => {
	it('starts one deck, holds the next in the other, primed in the click', () => {
		const { m, a, b } = rig(8);
		m.begin({ genre: 0, track: 0 });
		expect(a.log).toEqual(['load a']);
		expect(b.log).toEqual(['cue b']);
		expect(b.primed).toBe(true);
	});

	it('carries on from where another page left the track', () => {
		const { m, a } = rig(8);
		m.begin({ genre: 0, track: 1 }, 42);
		expect(a.log).toEqual(['load b @42']);
		expect(m.snapshot()).toMatchObject({ place: { track: 1 }, time: 42 });
	});

	it('goes quiet mid-blend, leaving only the incoming track paused', () => {
		const { m, a, b } = rig(8);
		m.begin({ genre: 0, track: 0 });
		m.next();
		m.pause();
		expect(a.playing).toBe(false);
		expect(b.playing).toBe(false);
		expect(m.snapshot()).toMatchObject({ front: 1, fading: 0 });
	});

	it('crosses into the next track as the first one ends', () => {
		const { m, a, b, at } = rig(8);
		m.begin({ genre: 0, track: 0 });
		a.at = 193;
		m.tick();
		expect(b.log).toContain('play');
		expect(m.snapshot()).toMatchObject({
			front: 1,
			place: { track: 1 },
			fading: 8,
			state: 'playing',
		});
		at(4000);
		m.tick();
		expect([a.volume, b.volume]).toEqual([57, 57]);
		at(8000);
		m.tick();
		expect(a.playing).toBe(false);
		expect([a.volume, b.volume]).toEqual([80, 80]);
		expect(a.log.at(-1)).toBe('cue c');
		expect(m.snapshot().fading).toBe(0);
	});

	it('cuts over when the deck behind will not start', () => {
		const { m, a, b, at } = rig(8, false);
		m.begin({ genre: 0, track: 0 });
		a.at = 195;
		m.tick();
		at(START_MS + 1);
		m.tick();
		expect(b.playing).toBe(false);
		expect(a.log).toContain('load b');
		expect(m.snapshot()).toMatchObject({
			front: 0,
			place: { track: 1 },
			fading: 0,
		});
	});

	it('cuts when fading is off, and goes on when a track ends', () => {
		const { m, a } = rig(0);
		m.begin({ genre: 0, track: 0 });
		a.at = 199;
		m.tick();
		expect(m.snapshot().place.track).toBe(0);
		a.emit('ended');
		expect(a.log).toContain('load b');
		expect(m.snapshot().place.track).toBe(1);
	});

	it('passes over a track that will not play', () => {
		vi.useFakeTimers();
		const { m, a } = rig(8);
		m.begin({ genre: 0, track: 0 });
		a.emit('error');
		vi.advanceTimersByTime(2000);
		expect(m.snapshot().place.track).toBe(1);
		vi.useRealTimers();
	});

	it('blends briefly on Next, and goes straight back on Prev', () => {
		const { m, b } = rig(8);
		m.begin({ genre: 0, track: 0 });
		m.next();
		expect(m.snapshot()).toMatchObject({ front: 1, fading: 3 });
		expect(b.log).toContain('play');
		const r = rig(8);
		r.m.begin({ genre: 0, track: 1 });
		r.m.prev();
		expect(r.a.log.at(-1)).toBe('load a');
	});

	it('takes up genres that arrive after the music started', () => {
		const r = rig(8);
		r.m.begin({ genre: 0, track: 2 });
		r.m.setMode('radio');
		r.m.setGenres([
			...genres,
			{
				slug: 'reel',
				title: 'R',
				tracks: [{ source: 'reel', id: 't/0', title: 'r' }],
			},
		]);
		r.m.jump({ genre: 1, track: 0 });
		expect(r.a.log.at(-1)).toBe('load t/0');
	});

	it('holds what the order says comes next, and follows a change of order', () => {
		const r = rig(8);
		r.m.begin({ genre: 0, track: 0 });
		expect(r.b.log).toEqual(['cue b']);
		r.m.setMode('radio');
		expect(r.b.log.length).toBeGreaterThanOrEqual(1);
		r.m.jump({ genre: 0, track: 2 });
		r.m.prev();
		expect(r.m.snapshot().place).toEqual({ genre: 0, track: 0 });
	});
});
