import assert from 'node:assert/strict';
import { test } from 'node:test';
import { tear } from './tear.ts';

test('a seed always tears the same way, and two seeds differ', () => {
	assert.equal(tear(3, { top: true }), tear(3, { top: true }));
	assert.notEqual(tear(3, { top: true }), tear(4, { top: true }));
});

test('a tear stays inside its depth and an untorn edge is straight', () => {
	const path = tear(9, { bottom: true }, 10, 20);
	assert.ok(path.startsWith('polygon(0% 0%, 100% 0%, '));
	const cuts = [...path.matchAll(/calc\(100% - ([\d.]+)px\)/g)].map((m) =>
		Number(m[1]),
	);
	assert.equal(cuts.length, 21);
	assert.ok(cuts.every((c) => c >= 0 && c <= 10));
});
