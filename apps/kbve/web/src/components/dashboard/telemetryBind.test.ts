// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { bindTelemetry, type TelemetryDeps } from './telemetryBind';
import { TelemetryAuthError } from './telemetryService';

const NOW = Date.parse('2026-11-21T12:00:00Z');
const flush = async () => {
	for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
};

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-tel data-tel-view="loading">
		<button data-tel-range="24h"></button><button data-tel-range="7d"></button>
		<span data-tel-updated></span><button data-tel-refresh disabled></button>
		<div data-tel-projects></div>
		<section data-tel-part="game" data-tel-frames-panel><ul data-tel-frames></ul><ul data-tel-renderers hidden></ul><p data-tel-error></p></section>
		<section data-tel-part="game"><ul data-tel-gevents></ul><p data-tel-error></p></section>
		<div data-tel-part="issues"><div data-tel-tile="events"><span data-v>0</span></div><div data-tel-tile="issues"><span data-v>0</span></div>
			<div data-tel-tile="new"><span data-v>0</span></div><div data-tel-tile="sessions"><span data-v>0</span></div></div>
		<section data-tel-part="vitals"><ul data-tel-vitals></ul><p data-tel-error></p></section>
		<section data-tel-part="issues"><span data-tel-issues-count></span><ul data-tel-issues></ul><p data-tel-error></p></section>
	</section>`;
	return document.querySelector('[data-tel]')!;
}

const ts = (h: number) => new Date(NOW - h * 3_600_000).toISOString().replace('T', ' ').replace('Z', '');
const GROUPS = [
	{ project: 'astro-kbve', fingerprint: 'aa11bb22', error_type: 'TypeError', sample_message: 'x is undefined', events: '40', sessions: '12', first_seen: ts(2), last_seen: ts(0.1) },
	{ project: 'astro-kbve', fingerprint: 'cc33dd44', error_type: 'Error', sample_message: 'old', events: '90', sessions: '3', first_seen: ts(600), last_seen: ts(1) },
];
const PERF = [{ project: 'astro-kbve', metric: 'lcp', samples: '50', sessions: '20', p50: '1500', p75: '2100', p95: '5000', renderer: null, first_seen: '', last_seen: '' }];

function deps(over: Partial<TelemetryDeps> = {}) {
	const calls = { groups: [] as number[], events: [] as string[], game: [] as string[], recent: [] as string[] };
	const d: TelemetryDeps = {
		token: async () => 't',
		now: () => NOW,
		groups: async (_t, h) => {
			calls.groups.push(h);
			return GROUPS;
		},
		perf: async () => PERF,
		events: async (_t, fp) => {
			calls.events.push(fp);
			return [
				{ timestamp: ts(0.1), project: 'astro-kbve', platform: 'web', release: 'kbve-web@1.0.383', environment: 'production', error_type: 'TypeError', message: 'x is undefined', stack: '', url: 'https://kbve.com/a/', user_id: '', session_id: 's', user_agent: '', handled: 0, extra: '' },
				{ timestamp: ts(0.5), project: 'astro-kbve', platform: 'web', release: 'kbve-web@1.0.382', environment: 'production', error_type: 'TypeError', message: 'x is undefined', stack: '', url: 'https://kbve.com/b/', user_id: '', session_id: 's2', user_agent: '', handled: 0, extra: '' },
			];
		},
		renderers: async (_t, _h, game) => {
			calls.game.push(game);
			return [{ project: 'rareicon', metric: 'frame_p95', renderer: 'webgpu', samples: '30', sessions: '4', p50: '9', p75: '11', p95: '20', first_seen: '', last_seen: '' }];
		},
		product: async () => [
			{ project: 'rareicon', name: 'walker_halted', events: '7', sessions: '2', users: '0', first_seen: ts(5), last_seen: ts(0.2) },
		],
		recent: async (_t, _p, name) => {
			calls.recent.push(name);
			return [{ timestamp: ts(0.2), project: 'rareicon', platform: 'web', release: '0.1.104', environment: 'production', name, url: '', session_id: '', extra: '{"tile":[3,4]}' }];
		},
		...over,
	};
	return { d, calls };
}

describe('bindTelemetry', () => {
	beforeEach(() => {
		history.replaceState(null, '', '/dashboard/telemetry/');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('loads issues and page speed once signed in, people hit first', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.dataset['telView']).toBe('ready');
		expect(calls.groups).toEqual([168]);
		expect([...root.querySelectorAll('.tel-issue')].map((i) => (i as HTMLElement).dataset['fp'])).toEqual(['aa11bb22', 'cc33dd44']);
		expect(root.querySelector('[data-tel-tile="events"] [data-v]')!.textContent).toBe('130');
		expect(root.querySelector('[data-tel-tile="new"] [data-v]')!.textContent).toBe('1');
		expect(root.querySelector('[data-tel-tile="sessions"] [data-v]')!.textContent).toBe('12');
		expect(root.querySelector('.tel-vital')!.getAttribute('data-rating')).toBe('good');
		off();
	});

	it('opens an issue into its newest event, steps to older ones, and keeps it in the URL', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-tel-open="aa11bb22"]') as HTMLElement).click();
		await flush();
		expect(calls.events).toEqual(['aa11bb22']);
		expect(location.search).toBe('?issue=aa11bb22');
		const detail = root.querySelector('[data-tel-detail="aa11bb22"]')!;
		expect(detail.textContent).toContain('kbve-web@1.0.383');
		(detail.querySelector('[data-tel-step="1"]') as HTMLElement).click();
		expect(root.querySelector('[data-tel-detail="aa11bb22"]')!.textContent).toContain('Event 2 of 2 kept');
		(root.querySelector('[data-tel-open="aa11bb22"]') as HTMLElement).click();
		expect(location.search).toBe('');
		off();
	});

	it('opens a game’s tab with its frames and events, and lists an event’s newest', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(calls.game).toEqual([]);
		expect([...root.querySelectorAll('[data-tel-product]')].map((b) => b.textContent)).toEqual(['kbve.com', 'Rareicon']);
		(root.querySelector('[data-tel-product="rareicon"]') as HTMLElement).click();
		await flush();
		expect(location.search).toBe('?product=rareicon');
		expect(root.hasAttribute('data-game')).toBe(true);
		expect(calls.game).toEqual(['rareicon']);
		expect(root.querySelector('[data-tel-renderers]')!.textContent).toContain('webgpu');
		expect([...root.querySelectorAll('.tel-issue')]).toHaveLength(0);
		(root.querySelector('[data-tel-event="walker_halted"]') as HTMLElement).click();
		await flush();
		expect(calls.recent).toEqual(['walker_halted']);
		expect(root.querySelector('[data-tel-recent="walker_halted"]')!.textContent).toContain('tile');
		expect(location.search).toBe('?product=rareicon&event=walker_halted');
		off();
	});

	it('asks for a wider window when the range changes', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-tel-range="24h"]') as HTMLElement).click();
		await flush();
		expect(calls.groups).toEqual([168, 24]);
		expect(location.search).toBe('?range=24h');
		off();
	});

	it('shows the staff gate when the metrics service refuses the account', async () => {
		const root = page();
		const { d } = deps({
			groups: async () => {
				throw new TelemetryAuthError(403);
			},
		});
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.dataset['telView']).toBe('forbidden');
		off();
	});

	it('says an issue’s events could not load, rather than that there are none', async () => {
		const root = page();
		const { d } = deps({
			events: async () => {
				throw new Error('HTTP 502');
			},
		});
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-tel-open="aa11bb22"]') as HTMLElement).click();
		await flush();
		expect(root.querySelector('[data-tel-detail="aa11bb22"]')!.textContent).toContain(
			'Could not load the events (HTTP 502)',
		);
		off();
	});

	it('writes a dash, not zero, when the issues cannot be read', async () => {
		const root = page();
		const { d } = deps({
			groups: async () => {
				throw new Error('Telemetry API error: 502');
			},
		});
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.querySelector('[data-tel-tile="events"] [data-v]')!.textContent).toBe('—');
		expect(root.querySelector<HTMLElement>('section[data-tel-part="issues"]')!.dataset['state']).toBe('error');
		off();
	});

	it('writes dashes over the counts when a refresh fails', async () => {
		const root = page();
		let down = false;
		const { d } = deps({
			groups: async () => {
				if (down) throw new Error('Telemetry API error: 502');
				return GROUPS;
			},
		});
		const off = bindTelemetry(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.querySelector('[data-tel-tile="events"] [data-v]')!.textContent).toBe('130');
		down = true;
		(root.querySelector('[data-tel-refresh]') as HTMLElement).click();
		await flush();
		expect(root.querySelector('[data-tel-tile="events"] [data-v]')!.textContent).toBe('—');
		off();
	});
});
