import assert from 'node:assert/strict';
import { test } from 'node:test';

import { stale } from './stale.mjs';

const index = (entries) => `version: v2\nlocks:\n${Object.entries(entries).map(([p, h]) => `  ${p}: ${h}\n`).join('')}`;
const LOCKS = { 'f/a/imports': '{}\n//bun.lock\n{ "packages": {} }\n', 'f/a/plain': '{}\n//bun.lock\n<empty>' };
const lockOf = (path) => LOCKS[path];

test('a changed script with imports is named', () => {
	assert.deepEqual(stale(index({ 'f/a/imports': '1' }), index({ 'f/a/imports': '2' }), lockOf), ['f/a/imports']);
});

test('a new script with imports is named', () => {
	assert.deepEqual(stale(index({}), index({ 'f/a/imports': '1' }), lockOf), ['f/a/imports']);
});

test('a script without imports locks the same every time, so it may change', () => {
	assert.deepEqual(stale(index({ 'f/a/plain': '1' }), index({ 'f/a/plain': '2', 'f/a/none': '1' }), lockOf), []);
});

test('an unchanged index names nothing', () => {
	const same = index({ 'f/a/imports': '1', 'f/a/plain': '1' });
	assert.deepEqual(stale(same, same, lockOf), []);
});
