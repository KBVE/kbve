import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fixesIn, updatedProblem } from './corrections.ts';

test('a correction is read with its date, kind and plain words', () => {
	const body = 'Text.\n\n<Correction date="2026-11-22">It said **five**; the [record](https://x/y) says six.</Correction>\n<Correction date="2026-11-24" kind="Clarification">\nThe vote was on Tuesday.\n</Correction>';
	assert.deepEqual(fixesIn(body), [
		{ date: '2026-11-22', kind: 'correction', text: 'It said five; the record says six.' },
		{ date: '2026-11-24', kind: 'clarification', text: 'The vote was on Tuesday.' },
	]);
});

test('a correction without a date, a known kind or words is refused', () => {
	assert.throws(() => fixesIn('<Correction>x</Correction>'), /needs a date/);
	assert.throws(() => fixesIn('<Correction date="2026-11-22" kind="Oops">x</Correction>'), /not Oops/);
	assert.throws(() => fixesIn('<Correction date="2026-11-22"> </Correction>'), /says nothing/);
});

test('an updated date must have a correction saying what changed', () => {
	const body = '<Correction date="2026-11-22">Fixed.</Correction>';
	assert.equal(updatedProblem(undefined, ''), undefined);
	assert.equal(updatedProblem(new Date('2026-11-22'), body), undefined);
	assert.match(updatedProblem(new Date('2026-11-23'), body)!, /no <Correction date="2026-11-23">/);
});
