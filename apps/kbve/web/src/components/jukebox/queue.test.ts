import { describe, expect, it } from 'vitest';
import { clock, start, step, trackAt, type Genre } from './queue';

const g = (slug: string, ids: string[]): Genre => ({
	slug,
	title: slug,
	tracks: ids.map((id) => ({ source: 'youtube', id, title: `t-${id}` })),
});
const genres = [g('a', ['a1', 'a2', 'a3']), g('b', ['b1'])];

describe('jukebox queue', () => {
	it('starts where a link points, else at the top', () => {
		expect(start(genres, 'b1')).toEqual({ genre: 1, track: 0 });
		expect(start(genres, 'a3')).toEqual({ genre: 0, track: 2 });
		expect(start(genres, 'nope')).toEqual({ genre: 0, track: 0 });
		expect(start(genres, null)).toEqual({ genre: 0, track: 0 });
	});

	it('steps round a genre without leaving it', () => {
		expect(step(genres, { genre: 0, track: 2 }, 1)).toEqual({
			genre: 0,
			track: 0,
		});
		expect(step(genres, { genre: 0, track: 0 }, -1)).toEqual({
			genre: 0,
			track: 2,
		});
		expect(step(genres, { genre: 1, track: 0 }, 1)).toEqual({
			genre: 1,
			track: 0,
		});
		expect(trackAt(genres, { genre: 1, track: 0 })?.title).toBe('t-b1');
	});

	it('reads a time the way a player shows it', () => {
		expect([clock(0), clock(65.9), clock(3725), clock(NaN)]).toEqual([
			'0:00',
			'1:05',
			'1:02:05',
			'0:00',
		]);
	});
});
