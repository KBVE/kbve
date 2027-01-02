import assert from 'node:assert/strict';
import { test } from 'node:test';
import { SIGNS, dailyReading, localDateKey } from './horoscope.ts';

test('the zodiac has twelve distinct signs and each has a daily reading', () => {
	assert.equal(SIGNS.length, 12);
	assert.equal(new Set(SIGNS.map((sign) => sign.slug)).size, 12);
	for (const sign of SIGNS) {
		const reading = dailyReading(sign, new Date(2027, 0, 2));
		assert.ok(reading.note && reading.move);
		assert.deepEqual(reading, dailyReading(sign, new Date(2027, 0, 2, 23)));
		assert.notDeepEqual(reading, dailyReading(sign, new Date(2027, 0, 3)));
	}
});

test('the displayed date follows the visitor’s local calendar day', () => {
	assert.equal(localDateKey(new Date(2027, 0, 2)), '2027-01-02');
	assert.equal(localDateKey(new Date(2027, 11, 31)), '2027-12-31');
});
