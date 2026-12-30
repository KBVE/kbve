import assert from 'node:assert/strict';
import { test } from 'node:test';
import { figures, translationProblem } from './translation.ts';

const piece = (body: string, more: Record<string, unknown> = {}) => ({
	body,
	data: { kind: 'news', topics: ['economy', 'world'], developing: false, sources: [{ url: 'https://a.example/1' }], updates: [], ...more },
});

test('numbers are read past links, and past how each language writes them', () => {
	assert.deepEqual(figures('Up 31% on [November 23](https://x.example/2026/11/23) and 1,200 seats'), ['1200', '23', '31']);
	assert.deepEqual(figures('Subió un 31 % el 23 de noviembre y 1.200 escaños'), ['1200', '23', '31']);
	assert.deepEqual(figures(':::figure{creditUrl="https://x/2026-04-30" ratio=4/5}\n![a](https://x/1280px.jpg)'), ['4', '5']);
});

test('a faithful translation passes', () => {
	assert.equal(translationProblem(piece('Closed up 31% on November 23.'), piece('Cerró con un alza del 31 % el 23 de noviembre.', { topics: ['world', 'economy'] })), undefined);
});

test('a translation that changes a fact is refused', () => {
	const en = piece('5 yes, 3 no on December 1.');
	assert.match(translationProblem(en, piece('5 sí, 4 no el 1 de diciembre.'))!, /figures .*missing 3; added 4/);
	assert.match(translationProblem(en, piece('5 sí y 3 no.'))!, /missing 1/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { kind: 'opinion' }))!, /kind/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { topics: ['economy'] }))!, /topics/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { developing: true }))!, /developing/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { sources: [] }))!, /sources/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { image: { src: 'https://x/y.jpg' } }))!, /image/);
	assert.match(translationProblem(en, piece('5 sí, 3 no el 1 de diciembre.', { updates: [{ date: new Date('2026-11-24') }] }))!, /updates/);
});
