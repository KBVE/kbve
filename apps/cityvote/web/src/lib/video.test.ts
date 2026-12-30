import assert from 'node:assert/strict';
import { test } from 'node:test';
import { thumbnail, videoId, videosIn } from './video.ts';

test('a story names its videos by id, each once', () => {
	const body = 'A.\n\n<Video id="MM7QGccszUU" title="T" channel="C" />\n<Video\n\ttitle="U"\n\tid=\'dQw4w9WgXcQ\'\n/>\n<Video id="MM7QGccszUU" title="T" channel="C" />';
	assert.deepEqual(videosIn(body), ['MM7QGccszUU', 'dQw4w9WgXcQ']);
});

test('an id that is not a YouTube one is refused', () => {
	assert.throws(() => videoId('https://www.youtube.com/watch?v=MM7QGccszUU'), /not a YouTube video id/);
	assert.throws(() => videosIn('<Video id="short" />'), /not a YouTube video id/);
});

test('the thumbnail falls back to the smaller size, and fails when there is none', async () => {
	const asked: string[] = [];
	const get = (async (url: string) => {
		asked.push(url);
		return new Response(url.includes('hqdefault') ? 'img' : null, { status: url.includes('hqdefault') ? 200 : 404 });
	}) as typeof fetch;
	assert.equal(new TextDecoder().decode(await thumbnail('MM7QGccszUU', get)), 'img');
	assert.deepEqual(asked, ['https://i.ytimg.com/vi_webp/MM7QGccszUU/sddefault.webp', 'https://i.ytimg.com/vi_webp/MM7QGccszUU/hqdefault.webp']);
	await assert.rejects(thumbnail('MM7QGccszUU', (async () => new Response(null, { status: 404 })) as typeof fetch), /no thumbnail/);
});
