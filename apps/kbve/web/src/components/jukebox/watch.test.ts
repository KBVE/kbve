// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vitest';
import {
	forgetWatched,
	keepWatched,
	mix,
	parseVideo,
	readWatched,
} from './watch';

describe('watch', () => {
	afterEach(() => localStorage.clear());

	it('reads a video out of any usual YouTube link', () => {
		const id = 'rmsPeSEzcPc';
		for (const link of [
			id,
			`https://www.youtube.com/watch?v=${id}`,
			`youtube.com/watch?v=${id}&list=PL1`,
			`https://youtu.be/${id}`,
			`https://m.youtube.com/watch?v=${id}`,
			`https://www.youtube.com/shorts/${id}`,
			`https://www.youtube.com/live/${id}`,
			`https://www.youtube-nocookie.com/embed/${id}`,
		])
			expect(parseVideo(link), link).toEqual({ id, at: 0 });
		expect(parseVideo(`https://youtu.be/${id}?t=90`)).toEqual({ id, at: 90 });
		expect(parseVideo(`https://youtube.com/watch?v=${id}&t=1h2m3s`)).toEqual({
			id,
			at: 3723,
		});
	});

	it('turns away what is not a YouTube video', () => {
		for (const bad of [
			'',
			'hello',
			'https://vimeo.com/123456789',
			'https://evil.com/watch?v=rmsPeSEzcPc',
			'https://youtube.com/watch?v=short',
			'https://youtube.com/@channel',
		])
			expect(parseVideo(bad), bad).toBeNull();
	});

	it('balances the two, and ducks the music under a playing video', () => {
		expect(mix(80, 50, false, true)).toEqual({ music: 80, watch: 80 });
		expect(mix(80, 0, false, true)).toEqual({ music: 0, watch: 80 });
		expect(mix(80, 75, false, true)).toEqual({ music: 80, watch: 40 });
		expect(mix(80, 50, true, true)).toEqual({ music: 24, watch: 80 });
		expect(mix(80, 50, true, false)).toEqual({ music: 80, watch: 80 });
	});

	it('keeps what was watched, latest first, with where it was left', () => {
		keepWatched({ id: 'aaaaaaaaaaa', title: 'A', at: 10 });
		keepWatched({ id: 'bbbbbbbbbbb', title: 'B', at: 0 });
		keepWatched({ id: 'aaaaaaaaaaa', title: 'A', at: 99 });
		expect(readWatched().map((w) => [w.id[0], w.at])).toEqual([
			['a', 99],
			['b', 0],
		]);
		expect(forgetWatched('aaaaaaaaaaa').map((w) => w.id[0])).toEqual(['b']);
	});
});
