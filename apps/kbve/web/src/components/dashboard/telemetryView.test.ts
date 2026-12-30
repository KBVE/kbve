import { describe, expect, it } from 'vitest';
import {
	extraPairs,
	frameRating,
	framesHtml,
	gameEventsHtml,
	productsFor,
	recentHtml,
	renderersHtml,
	browserOf,
	crumbsOf,
	eventHtml,
	issueRowsHtml,
	readFilters,
	shapeIssues,
	stackHtml,
	tally,
	vitalText,
	vitalTrack,
	writeFilters,
} from './telemetryView';

const NOW = Date.parse('2026-11-21T12:00:00Z');

describe('vitals', () => {
	it('reads milliseconds, seconds and the unitless shift score', () => {
		expect(vitalText('ttfb', 640.4)).toBe('640 ms');
		expect(vitalText('lcp', 2534)).toBe('2.53 s');
		expect(vitalText('cls', 0.042)).toBe('0.042');
		expect(vitalText('cls', 0.18)).toBe('0.18');
	});

	it('places p75 on a track that keeps the band edges in view', () => {
		const t = vitalTrack('lcp', 3000);
		expect(t.good).toBeCloseTo(41.7, 0);
		expect(t.poor).toBeCloseTo(66.7, 0);
		expect(vitalTrack('lcp', 99_999).at).toBe(100);
	});
});

describe('issues', () => {
	const g = (fp: string, events: number, sessions: number, firstH: number) => ({
		project: 'astro-kbve',
		fingerprint: fp,
		error_type: 'TypeError',
		sample_message: `boom ${fp}`,
		events: String(events),
		sessions: String(sessions),
		first_seen: new Date(NOW - firstH * 3_600_000).toISOString().replace('T', ' ').replace('Z', ''),
		last_seen: new Date(NOW - 60_000).toISOString().replace('T', ' ').replace('Z', ''),
	});

	it('ranks by people hit, then by events, and badges what began inside the window', () => {
		const issues = shapeIssues([g('aa11', 50, 2, 500), g('bb22', 5, 9, 3), g('cc33', 80, 2, 100)], 168, NOW, null);
		expect(issues.map((i) => i.fingerprint)).toEqual(['bb22', 'cc33', 'aa11']);
		expect(issues.map((i) => i.isNew)).toEqual([true, true, false]);
	});

	it('escapes messages it did not write', () => {
		const html = issueRowsHtml(shapeIssues([{ ...g('dd44', 1, 1, 1), sample_message: '<img src=x onerror=alert(1)>' }], 168, NOW, null), '', NOW);
		expect(html).not.toContain('<img');
		expect(html).toContain('&lt;img');
	});
});

describe('an event', () => {
	const ev = (over: Record<string, unknown> = {}) => ({
		timestamp: '2026-11-21 11:58:00',
		project: 'astro-kbve',
		platform: 'web',
		release: '',
		environment: 'production',
		error_type: 'TypeError',
		message: 'x is undefined',
		stack: 'TypeError: x is undefined\n    at run (https://kbve.com/_astro/page.abc.js:1:200)\n    at https://kbve.com/_astro/vendor.def.js:3:9',
		url: 'https://kbve.com/arcade/isometric/?q=1',
		user_id: '',
		session_id: 's1',
		handled: 0,
		extra: JSON.stringify({ breadcrumbs: [{ category: 'nav', message: 'to /arcade' }] }),
		user_agent: 'Mozilla/5.0 (Macintosh) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36',
		...over,
	});

	it('names the browser and its major version', () => {
		expect(browserOf('Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/131.0 Safari/537.36 Edg/131.0')).toBe('Edge 131');
		expect(browserOf('Mozilla/5.0 (iPhone) AppleWebKit/605 Version/18.1 Mobile/15E148 Safari/604.1')).toBe('Safari 18 mobile');
		expect(browserOf('Mozilla/5.0 (X11) Gecko/20100101 Firefox/133.0')).toBe('Firefox 133');
		expect(browserOf('')).toBe('—');
	});

	it('lets vendor frames recede behind the site’s own', () => {
		const html = stackHtml(ev().stack as string);
		expect(html.match(/data-vendor/g)).toHaveLength(1);
		expect(stackHtml('')).toContain('No stack');
	});

	it('knows the library bundles kbve.com serves from /_kbve/', () => {
		const live = [
			'Error: THREE.WebGLRenderer: Error creating WebGL context.',
			'at new Xh (https://kbve.com/_kbve/three.module.Cnlp-6ca.js:4220:24411)',
			'at https://kbve.com/_kbve/SpriteSheetBaker.bOIDC7Zi.js:5:117913',
			'at Dl (https://kbve.com/_kbve/client.UpaV6mF6.js:8:94923)',
			'at MessagePort.D (https://kbve.com/_kbve/scheduler.CIMWMoOa.js:1:1579)',
		].join('\n');
		const flags = [...stackHtml(live).matchAll(/<li( data-vendor)?>/g)].map((m) => !!m[1]);
		expect(flags).toEqual([false, true, false, true, true]);
	});

	it('keeps each fact beside its label', () => {
		const html = eventHtml([ev()] as never, 0, NOW);
		expect(html).toMatch(/<div><dt>Page<\/dt><dd>\/arcade\/isometric\/<\/dd><\/div>/);
	});

	it('reads breadcrumbs and tolerates extra that is not json', () => {
		expect(crumbsOf(ev().extra as string)).toEqual([{ category: 'nav', message: 'to /arcade' }]);
		expect(crumbsOf('nope')).toEqual([]);
	});

	it('shows the page, browser and a missing release plainly, and steps between events', () => {
		const html = eventHtml([ev(), ev({ url: 'https://kbve.com/' })] as never, 0, NOW);
		expect(html).toContain('/arcade/isometric/');
		expect(html).toContain('Chrome 131');
		expect(html).toContain('not sent');
		expect(html).toContain('Event 1 of 2 kept');
		expect(html).toMatch(/data-tel-step="-1" disabled/);
	});

	it('tallies a facet busiest first', () => {
		expect(tally(['/a', '/b', '/a', '/a'])).toEqual([
			{ v: '/a', n: 3, pct: 75 },
			{ v: '/b', n: 1, pct: 25 },
		]);
	});
});

describe('filters', () => {
	it('round-trips and refuses an issue id that is not a fingerprint', () => {
		const f = readFilters('?range=30d&product=rareicon&issue=ab12cd34ef&event=walker_halted');
		expect(f).toEqual({ range: '30d', product: 'rareicon', open: 'ab12cd34ef', event: 'walker_halted' });
		expect(writeFilters(f)).toBe('?range=30d&product=rareicon&issue=ab12cd34ef&event=walker_halted');
		expect(readFilters('?issue=<script>').open).toBe('');
		expect(writeFilters(readFilters(''))).toBe('');
	});
});

describe('products', () => {
	it('groups a game’s projects and gives an unlisted one its own tab', () => {
		const ps = productsFor(['astro-kbve', 'rareicon-web', 'arpg']);
		expect(ps.map((p) => p.id)).toEqual(['kbve', 'rareicon', 'arpg']);
		expect(ps[1].projects).toEqual(['rareicon-web', 'rareicon']);
		expect(ps[1].game).toBe('rareicon');
		expect(ps[2].game).toBeUndefined();
	});
});

describe('game panels', () => {
	const perf = (metric: string, p50: number, p95: number, samples = 40) => ({
		project: 'rareicon', metric, samples: String(samples), sessions: '5', p50: String(p50), p75: String(p50), p95: String(p95), renderer: null, first_seen: '', last_seen: '',
	});

	it('rates frames against 120 Hz and 60 Hz', () => {
		expect(frameRating(7)).toBe('good');
		expect(frameRating(12)).toBe('ni');
		expect(frameRating(25)).toBe('poor');
	});

	it('reads each window statistic and the hitches, and nothing from other projects', () => {
		const html = framesHtml([perf('frame_p50', 6.2, 9), perf('frame_p95', 14, 31), perf('hitch', 48, 120, 17), { ...perf('frame_p99', 1, 1), project: 'astro-kbve' }], 'rareicon');
		expect(html).toContain('Median frame');
		expect(html).toContain('6.2 ms');
		expect(html).toContain('Within 60 Hz');
		expect(html).toContain('Hitches');
		expect(html).not.toContain('99th percentile');
	});

	it('splits frame time by renderer, busiest first', () => {
		const html = renderersHtml(
			[
				{ ...perf('frame_p95', 9, 20, 10), renderer: 'webgl2' },
				{ ...perf('frame_p95', 7, 12, 30), renderer: 'webgpu' },
			],
			'rareicon',
		);
		expect(html.indexOf('webgpu')).toBeLessThan(html.indexOf('webgl2'));
		expect(html).toContain('75% of windows');
	});

	it('names what a game event means and lists the newest with their detail', () => {
		const ev = gameEventsHtml(
			[{ project: 'rareicon', name: 'walker_halted', events: '12', sessions: '3', users: '0', first_seen: '2026-11-21 10:00:00', last_seen: '2026-11-21 11:55:00' }],
			'rareicon',
			'walker_halted',
			NOW,
		);
		expect(ev).toContain('a walker stopped short of its goal');
		expect(ev).toContain('data-open');
		const recent = recentHtml(
			[{ timestamp: '2026-11-21 11:55:00', project: 'rareicon', platform: 'web', release: '0.1.104', environment: 'production', name: 'walker_halted', url: '', session_id: '', extra: JSON.stringify({ tile: [12, 4], reason: '<no path>' }) }],
			NOW,
		);
		expect(recent).toContain('5m ago');
		expect(recent).toContain('&lt;no path&gt;');
		expect(recentHtml([], NOW)).toContain('No events of this kind');
	});

	it('reads extra as pairs and survives a non-json one', () => {
		expect(extraPairs('{"a":1,"b":"x","breadcrumbs":[]}')).toEqual([['a', '1'], ['b', 'x']]);
		expect(extraPairs('oops')).toEqual([['extra', 'oops']]);
	});
});
