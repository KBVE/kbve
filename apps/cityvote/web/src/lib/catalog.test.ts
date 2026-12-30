import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const read = (lang: string) => JSON.parse(readFileSync(new URL(`../../../../../schemas/i18n/locales/${lang}/web.cityvote.json`, import.meta.url), 'utf8'));
const walk = (tree: unknown, at = ''): [string, string][] =>
	typeof tree === 'string' ? [[at, tree]] : Object.entries(tree as object).flatMap(([k, v]) => walk(v, at ? `${at}.${k}` : k));
const slots = (text: string) => [...text.matchAll(/\{\{(\w+)\}\}/g)].map((m) => m[1]).sort().join();

test('Spanish says everything English does, with the same slots', () => {
	const en = new Map(walk(read('en')));
	const es = new Map(walk(read('es')));
	assert.deepEqual([...en.keys()].filter((k) => !es.has(k)), [], 'missing in es');
	assert.deepEqual([...es.keys()].filter((k) => !en.has(k)), [], 'in es but not en');
	for (const [k, text] of en) assert.equal(slots(es.get(k)!), slots(text), k);
	for (const [k, text] of es) assert.ok(text.trim(), `${k} is empty`);
});
