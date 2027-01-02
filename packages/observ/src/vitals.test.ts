import { describe, expect, it } from 'vitest';

import { ClsTracker, rateVital, siblingEndpoint } from './vitals';

describe('rateVital', () => {
	it('treats the good boundary as good', () => {
		expect(rateVital('lcp', 2500)).toBe('good');
		expect(rateVital('lcp', 2500.1)).toBe('needs-improvement');
		expect(rateVital('lcp', 4000)).toBe('needs-improvement');
		expect(rateVital('lcp', 4000.1)).toBe('poor');
	});

	it('rates every metric on its own scale', () => {
		expect(rateVital('cls', 0.05)).toBe('good');
		expect(rateVital('cls', 0.2)).toBe('needs-improvement');
		expect(rateVital('cls', 0.3)).toBe('poor');
		expect(rateVital('inp', 150)).toBe('good');
		expect(rateVital('ttfb', 900)).toBe('needs-improvement');
		expect(rateVital('fcp', 5000)).toBe('poor');
	});

	it('rates zero as good', () => {
		expect(rateVital('cls', 0)).toBe('good');
		expect(rateVital('lcp', 0)).toBe('good');
	});
});

describe('siblingEndpoint', () => {
	it('swaps the last path segment', () => {
		expect(
			siblingEndpoint(
				'https://metrics.kbve.com/api/v1/ingest/errors',
				'perf',
			),
		).toBe('https://metrics.kbve.com/api/v1/ingest/perf');
		expect(
			siblingEndpoint(
				'https://metrics.kbve.com/api/v1/ingest/errors',
				'events',
			),
		).toBe('https://metrics.kbve.com/api/v1/ingest/events');
	});

	it('leaves a segment-less endpoint alone', () => {
		expect(siblingEndpoint('errors', 'perf')).toBe('errors');
	});

	it('drops a query string along with the segment it was attached to', () => {
		expect(siblingEndpoint('https://x/a/errors?k=1', 'perf')).toBe(
			'https://x/a/perf',
		);
	});
});

describe('ClsTracker', () => {
	it('sums shifts the user did not cause', () => {
		const cls = new ClsTracker();
		cls.add({ value: 0.05, hadRecentInput: false });
		cls.add({ value: 0.02, hadRecentInput: false });
		expect(cls.value).toBeCloseTo(0.07);
	});

	it('ignores shifts within the input window', () => {
		const cls = new ClsTracker();
		cls.add({ value: 0.5, hadRecentInput: true });
		expect(cls.value).toBe(0);
	});

	it('starts at zero', () => {
		expect(new ClsTracker().value).toBe(0);
	});
});
