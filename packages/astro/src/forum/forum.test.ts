import assert from 'node:assert/strict';
import { test } from 'vitest';
import { plain, shorten, threadPost } from './index';

// What services/forum/src/publish.rs refuses in a thread's text.
const REFUSED = ['![', ']:', '][', '](', '<', '\\', '://'];

test('nothing the forum refuses is left in the words', () => {
	for (const text of [
		'The mayor said [sic]: no',
		'Awww. Cute, visit www. today or www.x.com',
		'wow![1] and ![badge] and ![alt](https://x/y.png)',
		'ftp://x s3://bucket xhttps://y HTTPS://Z ://',
		'[nested [inner](https://a/x) link](https://b/y)',
		'[x](https://en.wikipedia.org/wiki/A_(b)) [y][1] [z][]',
		'a < b, <b>bold</b>, <https://x/>, \\[x\\](https://x)',
		'[a](b)(c) [a][b][c] ]([ ![[',
		'zero\u200bwidth \u202eturned',
		']\u200b(x) :\u200b//x a:\\//b',
		'one\ttwo',
	])
		for (const bad of REFUSED) assert.ok(!plain(text).includes(bad), `${text} -> ${plain(text)} has ${bad}`);
});

test('ordinary words are left as they are', () => {
	for (const text of ['AT&T rose 5% (see below).', '"Thank you," he said. *Really.*', 'It cost $4: a lot', 'a [1] b']) assert.equal(plain(text), text);
	assert.equal(plain('[the report](https://x.org/a_(b)) says'), 'the report says');
	for (const text of ['Awww. Cute', 'the Www. Club', '\u{1f468}\u200d\u{1f469}\u200d\u{1f467}', 'می‌خواهم']) assert.equal(plain(text), text);
	assert.equal(plain('#1 in #boston'), 'No. 1 in boston');
});

test('a long opening is cut whole, by bytes, at a space', () => {
	for (const text of ['日'.repeat(1300) + '😀', '日本語'.repeat(700), '😀'.repeat(900), 'word '.repeat(900), 'x'.repeat(5000)]) {
		const cut = shorten(text);
		assert.ok(Buffer.byteLength(cut) <= 2005, text.slice(0, 5));
		assert.ok(cut.isWellFormed() && cut.length > 400);
	}
	assert.equal(shorten('short enough'), 'short enough');
});

test('a long line takes no time', () => {
	const start = Date.now();
	for (const text of ['a'.repeat(50_000), '<a '.repeat(20_000), '['.repeat(50_000), '[x]('.repeat(20_000)]) plain(text);
	assert.ok(Date.now() - start < 2000);
});

test('a summary is the whole of what a thread says of its article', () => {
	const post = threadPost({ poster: 'a', id: '0'.repeat(32), space: 'tech', title: 'T', description: 'Hook.', summary: 'What [happened](https://e.com).', markdown: 'First.', url: 'https://site.example/a/', linkText: 'Read it', tags: [] });
	assert.equal(post.body, 'What happened.\n\n[Read it](https://site.example/a/)');
});

test('a thread is its article, and the only link is to it', () => {
	const post = threadPost({ poster: 'a', id: '0'.repeat(32), space: 'tech', title: 'T', description: 'See [x](https://e.com) <b>now</b>', markdown: "import X from 'x';\n\n<X />\n\nFirst [b](https://e.com).\n\nSecond.", url: 'https://site.example/posts/a/', linkText: 'Read it', label: 'Opinion.', tags: ['site'] });
	assert.equal(post.body, '*Opinion.*\n\n**See x now**\n\nFirst b.\n\n[Read it](https://site.example/posts/a/)');
	assert.deepEqual(post.also_in, []);
	assert.deepEqual(Object.keys(post).sort(), ['also_in', 'body', 'id', 'poster', 'space', 'tags', 'title']);
});
