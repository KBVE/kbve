import { describe, expect, it } from 'vitest';
import { Order } from './order';
import type { Genre, Place } from './queue';

const g = (slug: string, n: number): Genre => ({
	slug,
	title: slug,
	tracks: Array.from({ length: n }, (_, i) => ({
		source: 'youtube',
		id: `${slug}${i}`,
		title: `${slug}${i}`,
	})),
});
const genres = [g('a', 4), g('b', 3)];
const at = (genre: number, track: number): Place => ({ genre, track });

function play(o: Order, from: Place, n: number) {
	const seen: Place[] = [from];
	for (let i = 0; i < n; i++) seen.push(o.take(seen.at(-1)!));
	return seen;
}

describe('jukebox order', () => {
	it('goes through a genre in order and round', () => {
		const o = new Order(genres);
		expect(play(o, at(0, 2), 3)).toEqual([
			at(0, 2),
			at(0, 3),
			at(0, 0),
			at(0, 1),
		]);
	});

	it('answers the same next track until it is taken', () => {
		const o = new Order(genres, 'radio');
		const first = o.peek(at(0, 0));
		expect(o.peek(at(0, 0))).toEqual(first);
		expect(o.take(at(0, 0))).toEqual(first);
	});

	it('shuffles a genre without a repeat until it is all heard', () => {
		const o = new Order(genres, 'shuffle');
		const round = play(o, at(1, 0), 2);
		expect(new Set(round.map((p) => p.track)).size).toBe(3);
		expect(round.every((p) => p.genre === 1)).toBe(true);
		const next = o.take(round.at(-1)!);
		expect(next).not.toEqual(round.at(-1));
	});

	it('plays every genre on the radio', () => {
		const o = new Order(genres, 'radio');
		const round = play(o, at(0, 0), 6);
		expect(new Set(round.map((p) => `${p.genre}:${p.track}`)).size).toBe(7);
		expect(new Set(round.map((p) => p.genre)).size).toBe(2);
	});

	it('steps back through what was heard, then by place', () => {
		const o = new Order(genres, 'shuffle');
		const [a, b] = play(o, at(0, 1), 1);
		expect(o.back(b)).toEqual(a);
		expect(o.back(a)).toEqual(at(0, 0));
	});
});
