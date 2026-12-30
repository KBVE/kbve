import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readLedger, storyProblem } from './story-files.ts';
import { newUlid, ulidProblem } from './ulid.ts';

const A = newUlid();
const B = newUlid();
const story = (ulid: string, more = '') => `---\nulid: '${ulid}'\ntitle: T\n${more}---\n\nText.\n`;
const ledger = new Map([[A, 'one'], [B, 'two']]);
const check = (files: Record<string, string>, l = ledger) => storyProblem(new Map(Object.entries(files)), l);

test('two good stories pass, and a ulid in the text is not one', () => {
	assert.equal(check({ 'one.mdx': story(A) + `ulid: '${B}'\n`, 'two.mdx': story(B) }), undefined);
});

test('a ulid used twice, changed, or not in the ledger is refused', () => {
	assert.match(check({ 'one.mdx': story(A), 'two.mdx': story(A) })!, /share the ulid/);
	assert.match(check({ 'one.mdx': story(newUlid()) })!, /must not change/);
	assert.match(check({ 'three.mdx': story(newUlid()) })!, /not three's/);
	assert.match(check({ 'two.mdx': story(A) })!, /must not change/);
});

test('a ulid written any other way is refused, not skipped', () => {
	for (const line of [`"ulid": '${A}'`, `'ulid': '${A}'`, `ulid : '${A}'`, `ulid: "${A}"`, `ulid: ${A}`, `ulid: &a '${A}'`, `ulid: !!str '${A}'`, `ulid: '${A}' # x`, ` ulid: '${A}'`, `ulid: '${A.toUpperCase()}'`, `ulid: >-\n  ${A}`, `? ulid\n: '${A}'`, `{ulid: '${A}'}`, ''])
		assert.match(check({ 'one.mdx': `---\n${line}\ntitle: T\n---\n\nText.\n` })!, /needs one line/, line);
	assert.match(check({ 'one.mdx': story(A, `ulid: '${A}'\n`) })!, /needs one line/);
	for (const text of [`﻿${story(A)}`, story(A).replace(/\n/g, '\r\n'), `+++\nulid = '${A}'\n+++\n`]) assert.match(check({ 'one.mdx': text })!, /no frontmatter/);
});

test('a file name that could share an address is refused', () => {
	for (const name of ['one.md', 'One.mdx', 'one/index.mdx', 'one/Index.mdx', 'foo.bar.mdx', 'foo bar.mdx', 'foo--bar.mdx', 'one.MDX']) assert.match(check({ [name]: story(A) })!, /one file named like/, name);
});

test('the ledger refuses a repeat or a line it cannot read', () => {
	assert.throws(() => readLedger(`${A} one\n${A} two\n`), /twice/);
	assert.throws(() => readLedger('nonsense\n'), /cannot read/);
	assert.equal(readLedger(`${A} one\n`).get(A), 'one');
});

test('a ulid is made as the database makes one, and a made-up one is refused', () => {
	assert.equal(Number.parseInt(newUlid(1_790_000_000_000).slice(0, 12), 16), 1_790_000_000_000);
	assert.equal(ulidProblem(newUlid()), undefined);
	for (const bad of ['', 'abc', 'f'.repeat(32), '0'.repeat(32), `${A.slice(0, 12)}${'0'.repeat(20)}`, A.toUpperCase(), `${A}\n`, newUlid(Date.now() + 3 * 86_400_000)]) assert.ok(ulidProblem(bad), bad);
});

test('a translation sits under its language, named for its original, with no ulid', () => {
	const es = (more = '') => `---\nlang: es\noriginal: one\ntitle: T\n${more}---\n\nTexto.\n`;
	assert.equal(check({ 'one.mdx': story(A), 'es/one.mdx': es() }), undefined);
	assert.match(check({ 'one.mdx': story(A), 'es/three.mdx': es().replace('original: one', 'original: three') })!, /three.mdx is not one/);
	assert.match(check({ 'one.mdx': story(A), 'es/one.mdx': es().replace('original: one', 'original: two') })!, /original: one/);
	assert.match(check({ 'one.mdx': story(A), 'es/one.mdx': es(`ulid: '${B}'\n`) })!, /no ulid of its own/);
	assert.match(check({ 'one.mdx': story(A), 'fr/one.mdx': es() })!, /only translated into es/);
});
