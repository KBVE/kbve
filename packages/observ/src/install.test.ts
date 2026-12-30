// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Observer } from './client';

const driven = (value: boolean) =>
	Object.defineProperty(navigator, 'webdriver', { configurable: true, get: () => value });

afterEach(() => {
	vi.restoreAllMocks();
	delete (navigator as { webdriver?: boolean }).webdriver;
});

const listening = () => {
	const spy = vi.spyOn(window, 'addEventListener');
	return () => spy.mock.calls.map((c) => c[0]);
};

describe('install', () => {
	it('stays out of a browser that automation drives', () => {
		driven(true);
		const events = listening();
		new Observer({ endpoint: 'https://metrics.test/api/v1/ingest/errors', project: 'test', captureVitals: true }).install();
		expect(events()).not.toContain('error');
		expect(events()).not.toContain('unhandledrejection');
	});

	it('listens in a visitor’s browser', () => {
		driven(false);
		const events = listening();
		new Observer({ endpoint: 'https://metrics.test/api/v1/ingest/errors', project: 'test' }).install();
		expect(events()).toContain('error');
		expect(events()).toContain('unhandledrejection');
	});
});

describe('the page address', () => {
	it('is reported without its fragment, on every kind of event', () => {
		driven(false);
		const bodies: string[] = [];
		vi.stubGlobal('fetch', (_: string, init: { body: string }) => {
			bodies.push(init.body);
			return Promise.resolve({ ok: true });
		});
		history.replaceState(null, '', '/auth/callback?next=/a#access_token=secret-token');

		const o = new Observer({ endpoint: 'https://metrics.test/api/v1/ingest/errors', project: 'test' }).install();
		window.dispatchEvent(new ErrorEvent('error', { message: 'boom', error: new Error('boom') }));
		window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason: new Error('late') }));
		o.captureException(new Error('caught'));
		o.trackEvent('signed_in');
		o['trackVital']({ metric: 'LCP', value: 1, rating: 'good' } as never);
		o.stop();

		const events = bodies.flatMap((b) => JSON.parse(b).events as { url: string }[]);
		expect(events).toHaveLength(5);
		for (const e of events) expect(e.url).toMatch(/\/auth\/callback\?next=\/a$/);
		expect(bodies.join()).not.toContain('secret-token');
		vi.unstubAllGlobals();
	});
});
