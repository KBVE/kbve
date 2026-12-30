// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: vi.fn(),
	SUPABASE_URL: 'https://sb.test',
}));

import { $auth } from '@kbve/droid/state/auth';
import { bindClickHouse, type ClickHouseDeps } from './clickhouseBind';
import { ForbiddenError } from './clickhouseService';

const flush = async () => {
	for (let i = 0; i < 8; i++) await new Promise((r) => setTimeout(r, 0));
};

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-ch data-ch-view="loading">
		<button data-ch-range="1h"></button><button data-ch-range="6h"></button>
		<span data-ch-updated></span><button data-ch-refresh disabled></button>
		<button data-ch-hb aria-pressed="false"></button>
		<div data-ch-vol><div data-ch-vol-plot></div></div>
		<div data-ch-part="stats"><div data-ch-tile="total"><span data-v></span><span data-d hidden></span></div><div data-ch-tile="error"><span data-v></span><span data-d hidden></span></div>
			<div data-ch-tile="warn"><span data-v></span></div><div data-ch-tile="ns"><span data-v></span></div><div data-ch-tile="svc"><span data-v></span></div>
			<div data-ch-mix><span data-ch-mix-n="error"></span><span data-ch-mix-n="warn"></span><span data-ch-mix-n="info"></span><span data-ch-mix-n="other"></span></div></div>
		<div data-ch-scope hidden><div data-ch-chips></div><button data-ch-clear></button></div>
		<section data-ch-part="alerts"><span data-ch-alerts-count></span><ul data-ch-alerts></ul><p data-ch-error></p></section>
		<section data-ch-part="stats"><span data-ch-ns-count></span><ul data-ch-ns></ul><p data-ch-error></p></section>
		<section data-ch-part="groups"><span data-ch-groups-count></span><ul data-ch-groups></ul><p data-ch-error></p></section>
		<section data-ch-part="feed"><button data-ch-level=""></button><button data-ch-level="error"></button>
			<form data-ch-search><input data-ch-q /></form><button data-ch-live aria-pressed="false"><span data-ch-live-label></span></button>
			<span data-ch-feed-count></span><ul data-ch-feed></ul><p data-ch-error></p></section>
	</section>`;
	return document.querySelector('[data-ch]')!;
}

const STATS = [
	{ pod_namespace: 'talos', service: 'cri', level: 'error', cnt: 177 },
	{ pod_namespace: 'buildkit', service: 'buildkitd', level: 'warn', cnt: 5708 },
];

const FIRING = { timestamp: '2026-11-20 11:59:00', status: 'firing', pod: '', service: '', fingerprint: 'f' };

function deps(over: Partial<ClickHouseDeps> = {}) {
	const calls = {
		stats: [] as number[],
		statsOpts: [] as { offset?: number; hideHeartbeat?: boolean }[],
		groups: [] as string[],
		feed: [] as unknown[],
		volume: [] as { minutes: number; bucket: number; ns: string; hide: boolean }[],
		alerts: [] as number[],
	};
	const d: ClickHouseDeps = {
		token: async () => 't',
		now: () => Date.parse('2026-11-20T12:00:00Z'),
		stats: async (_t, minutes, opts = {}) => {
			calls.stats.push(minutes);
			calls.statsOpts.push(opts);
			// The window before had half the errors.
			return opts.offset ? [{ ...STATS[0], cnt: 88 }, STATS[1]] : STATS;
		},
		groups: async (_t, _m, ns) => {
			calls.groups.push(ns);
			return [
				{ pod_namespace: 'talos', service: 'cri', signature: 'sig', cnt: 118, first_seen: '2026-11-19 00:00:00', last_seen: '2026-11-20 11:58:00', trend: [], sample: 's' },
			];
		},
		feed: async (_t, q) => {
			calls.feed.push(q);
			return [
				{ timestamp: '2026-11-20 11:59:00', pod_namespace: 'talos', service: 'cri', level: 'error', message: 'boom', pod_name: 'p', metadata: '' },
			];
		},
		alerts: async (_t, minutes) => {
			calls.alerts.push(minutes);
			return [
				{ ...FIRING, alertname: 'KubePodCrashLooping', severity: 'warning', namespace: 'talos', summary: 'crash', starts_at: '2026-11-20 11:00:00' },
				{ ...FIRING, alertname: 'NodeDown', severity: 'critical', namespace: '', summary: '', starts_at: '2026-11-20 11:50:00' },
			];
		},
		volume: async (_t, minutes, bucket, ns, hide) => {
			calls.volume.push({ minutes, bucket, ns, hide });
			return [{ bucket: '2026-11-20 11:55:00', tone: 'error', cnt: 7 }];
		},
		...over,
	};
	return { d, calls };
}

describe('bindClickHouse', () => {
	beforeEach(() => {
		history.replaceState(null, '', '/dashboard/clickhouse/');
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('loads the summary, namespaces, digest and feed once signed in', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();

		expect(root.dataset['chView']).toBe('ready');
		expect(calls.stats).toEqual([360, 360]);
		expect(calls.statsOpts).toEqual([{ hideHeartbeat: true }, { offset: 360, hideHeartbeat: true }]);
		expect(root.querySelector('[data-ch-tile="total"] [data-v]')!.textContent).toBe('5,885');
		expect(root.querySelector('[data-ch-tile="error"] [data-d]')!.textContent).toBe('+101% vs previous 6h');
		expect(root.querySelector('[data-ch-tile="error"] [data-v]')!.textContent).toBe('177');
		expect(root.querySelectorAll('[data-ch-ns] .chx-ns')).toHaveLength(2);
		expect(root.querySelector('[data-ch-ns] .chx-ns')!.getAttribute('data-ns')).toBe('talos');
		expect(root.querySelector('[data-ch-groups]')!.textContent).toContain('×118');
		expect(root.querySelector('[data-ch-feed]')!.textContent).toContain('boom');
		root.querySelectorAll('[data-ch-part]').forEach((el) =>
			expect((el as HTMLElement).dataset['state']).toBe('full'),
		);
		off();
	});

	it('shows dashes and no all-clear for a window without a single log line', async () => {
		const root = page();
		const { d } = deps({ stats: async () => [], groups: async () => [] });
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		for (const id of ['total', 'error', 'warn', 'ns', 'svc'])
			expect(root.querySelector(`[data-ch-tile="${id}"] [data-v]`)!.textContent).toBe('—');
		const groups = root.querySelector<HTMLElement>('[data-ch-part="groups"]')!;
		expect(groups.dataset['state']).toBe('error');
		expect(groups.querySelector('[data-ch-error]')!.textContent).toBe('No log lines in this window');
		off();
	});

	it('says the alert feed has stopped rather than that nothing fires', async () => {
		const root = page();
		const { d } = deps({
			alerts: async () => {
				throw new Error('The alert feed has stopped');
			},
		});
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		const alerts = root.querySelector<HTMLElement>('[data-ch-part="alerts"]')!;
		expect(alerts.dataset['state']).toBe('error');
		expect(alerts.querySelector('[data-ch-error]')!.textContent).toBe('The alert feed has stopped');
		expect(alerts.querySelector('[data-ch-alerts-count]')!.textContent).toBe('');
		off();
	});

	it('scopes the digest and feed to a picked namespace and keeps it in the URL', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();

		(root.querySelector('[data-pick-ns="talos"]') as HTMLElement).click();
		await flush();
		expect(calls.groups.at(-1)).toBe('talos');
		expect(calls.volume.at(-1)).toEqual({ minutes: 360, bucket: 300, ns: 'talos', hide: true });
		expect(calls.feed.at(-1)).toMatchObject({ namespace: 'talos' });
		expect(calls.stats).toHaveLength(2);
		expect(location.search).toBe('?ns=talos');
		expect((root.querySelector('[data-ch-scope]') as HTMLElement).hidden).toBe(false);
		expect(root.querySelector('[data-ch-tile="total"] [data-v]')!.textContent).toBe('177');

		(root.querySelector('[data-ch-level="error"]') as HTMLElement).click();
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ namespace: 'talos', level: 'error' });
		expect(location.search).toBe('?ns=talos&level=error');

		(root.querySelector('[data-ch-unset="ns"]') as HTMLElement).click();
		await flush();
		expect(calls.groups.at(-1)).toBe('');
		expect(location.search).toBe('?level=error');

		(root.querySelector('[data-ch-clear]') as HTMLElement).click();
		await flush();
		expect(location.search).toBe('');
		expect((root.querySelector('[data-ch-scope]') as HTMLElement).hidden).toBe(true);
		off();
	});

	it('narrows the feed to a line’s service or pod and lists every filter as a chip', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();

		(root.querySelector('[data-ch-feed] [data-ch-filter="svc"]') as HTMLElement).click();
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ namespace: 'talos', service: 'cri' });
		expect(location.search).toBe('?ns=talos&svc=cri');

		(root.querySelector('[data-ch-feed] [data-ch-filter="pod"]') as HTMLElement).click();
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ namespace: 'talos', service: 'cri', podName: 'p' });
		const chips = [...root.querySelectorAll('[data-ch-chips] .chx-chip__v')].map((c) => c.textContent);
		expect(chips).toEqual(['talos', 'cri', 'p']);

		(root.querySelector('[data-ch-unset="svc"]') as HTMLElement).click();
		await flush();
		expect(location.search).toBe('?ns=talos&pod=p');
		off();
	});

	it('lists firing alerts worst first and scopes to an alert’s namespace', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(calls.alerts).toEqual([360]);
		const names = [...root.querySelectorAll('[data-ch-alerts] .chx-al__name')].map((n) => n.textContent);
		expect(names).toEqual(['NodeDown', 'KubePodCrashLooping']);
		expect(root.querySelector('[data-ch-alerts-count]')!.textContent).toBe('2 firing');
		(root.querySelector('[data-ch-alerts] [data-ch-filter="ns"]') as HTMLElement).click();
		await flush();
		expect(location.search).toBe('?ns=talos');
		off();
	});

	it('tails the feed every five seconds and marks only the new lines', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
		const root = page();
		let n = 0;
		const { d } = deps({
			feed: async () => {
				n += 1;
				const line = (i: number) =>
					({ timestamp: `2026-11-20 11:59:0${i}`, pod_namespace: 'talos', service: 'cri', level: 'error', message: `m${i}`, pod_name: 'p', metadata: '' }) as never;
				return n < 3 ? [line(1)] : [line(2), line(1)];
			},
		});
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-ch-live]') as HTMLElement).click();
		await flush();
		expect(root.querySelector('[data-ch-live]')!.getAttribute('aria-pressed')).toBe('true');
		vi.advanceTimersByTime(5_000);
		await flush();
		const rows = [...root.querySelectorAll<HTMLElement>('[data-ch-feed] .chx-log')];
		expect(rows).toHaveLength(2);
		expect(rows[0].hasAttribute('data-new')).toBe(true);
		expect(rows[1].hasAttribute('data-new')).toBe(false);
		off();
		vi.useRealTimers();
	});

	it('holds the tail still while a line is open', async () => {
		vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-ch-live]') as HTMLElement).click();
		await flush();
		const before = calls.feed.length;
		(root.querySelector('[data-ch-feed] details') as HTMLDetailsElement).open = true;
		vi.advanceTimersByTime(15_000);
		await flush();
		expect(calls.feed.length).toBe(before);
		expect(root.querySelector('[data-ch-live-label]')!.textContent).toBe('Paused');
		off();
		vi.useRealTimers();
	});

	it('answers / with the search box and Esc with clearing the filters', async () => {
		history.replaceState(null, '', '/dashboard/clickhouse/?level=error');
		const root = page();
		const { d } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		document.dispatchEvent(new KeyboardEvent('keydown', { key: '/' }));
		expect(document.activeElement).toBe(root.querySelector('[data-ch-q]'));
		document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
		expect(document.activeElement).not.toBe(root.querySelector('[data-ch-q]'));
		document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
		await flush();
		expect(location.search).toBe('');
		off();
	});

	it('reads one volume bucket’s lines when its bar is clicked', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-ch-vol-plot]') as HTMLElement).dispatchEvent(
			new MouseEvent('click', { bubbles: true, clientX: 0 }),
		);
		await flush();
		const q = calls.feed.at(-1) as { fromTs: number; toTs: number };
		expect(q.toTs - q.fromTs).toBe(300);
		expect(location.search).toMatch(/^\?from=\d+&to=\d+$/);
		expect(root.querySelector('[data-ch-chips] .chx-chip__k')!.textContent).toBe('Time');
		(root.querySelector('[data-ch-unset="time"]') as HTMLElement).click();
		await flush();
		expect(location.search).toBe('');
		off();
	});

	it('leaves heartbeats out until they are asked for', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ hideHeartbeat: true });
		(root.querySelector('[data-ch-hb]') as HTMLElement).click();
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ hideHeartbeat: false });
		expect(calls.statsOpts.at(-1)).toMatchObject({ hideHeartbeat: false });
		expect(calls.volume.at(-1)).toMatchObject({ hide: false });
		expect(location.search).toBe('?hb=1');
		expect(root.querySelector('[data-ch-hb]')!.getAttribute('aria-pressed')).toBe('true');
		off();
	});

	it('opens a digest group’s own lines in the feed', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-ch-trace]') as HTMLElement).click();
		await flush();
		expect(calls.feed.at(-1)).toMatchObject({ namespace: 'talos', level: 'error', search: 'sig' });
		expect(location.search).toBe('?ns=talos&level=error&q=sig');
		off();
	});

	it('does not compare a week against data retention has dropped', async () => {
		history.replaceState(null, '', '/dashboard/clickhouse/?range=7d');
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(calls.stats).toEqual([10080]);
		expect((root.querySelector('[data-ch-tile="error"] [data-d]') as HTMLElement).hidden).toBe(true);
		off();
	});

	it('reads its filters from the URL it was opened with', async () => {
		history.replaceState(null, '', '/dashboard/clickhouse/?range=24h&level=error');
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(calls.stats).toEqual([1440, 1440]);
		expect(calls.feed[0]).toMatchObject({ minutes: 1440, level: 'error' });
		expect(root.querySelector('[data-ch-range="6h"]')!.getAttribute('aria-pressed')).toBe('false');
		off();
	});

	it('shows the staff gate when the proxy refuses the account', async () => {
		const root = page();
		const { d } = deps({
			stats: async () => {
				throw new ForbiddenError();
			},
		});
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.dataset['chView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		off();
	});

	it('keeps the other panels when one query fails', async () => {
		const root = page();
		const { d } = deps({
			groups: async () => {
				throw new Error('ClickHouse logs API error: 502');
			},
		});
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		const groups = root.querySelector<HTMLElement>('[data-ch-part="groups"]')!;
		expect(groups.dataset['state']).toBe('error');
		expect(groups.querySelector('[data-ch-error]')!.textContent).toContain('502');
		expect(root.querySelector<HTMLElement>('[data-ch-part="feed"]')!.dataset['state']).toBe('full');
		off();
	});

	it('applies, saves and removes views, keeping them in the given storage', async () => {
		const root = page();
		root.insertAdjacentHTML(
			'afterbegin',
			'<ul data-ch-views></ul><details open><form data-ch-view-save><input data-ch-view-name /></form></details>',
		);
		const stored = new Map<string, string>();
		const storage = { getItem: (k: string) => stored.get(k) ?? null, setItem: (k: string, v: string) => void stored.set(k, v) };
		const { d, calls } = deps({ storage });
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		const pressed = () => root.querySelector('[data-ch-views] [aria-pressed="true"]')?.textContent;
		expect(pressed()).toBe('All · 6h');

		root.querySelector<HTMLElement>('[data-ch-saved="errors-24h"]')!.click();
		await flush();
		expect(location.search).toBe('?range=24h&level=error');
		expect(calls.feed.at(-1)).toMatchObject({ minutes: 1440, level: 'error' });
		expect(calls.alerts.at(-1)).toBe(1440);
		expect(pressed()).toBe('Errors · 24h');

		(root.querySelector('[data-pick-ns="talos"]') as HTMLElement).click();
		await flush();
		expect(pressed()).toBeUndefined();
		root.querySelector<HTMLInputElement>('[data-ch-view-name]')!.value = 'Talos errors';
		root.querySelector('form[data-ch-view-save]')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		expect(pressed()).toBe('Talos errors');
		expect(root.querySelector('details')!.hasAttribute('open')).toBe(false);
		expect(JSON.parse(stored.get('clickhouse:views')!).at(-1)).toMatchObject({ name: 'Talos errors', query: '?range=24h&ns=talos&level=error' });

		root.querySelector<HTMLElement>('[data-ch-saved-drop="warnings-24h"]')!.click();
		expect(root.querySelector('[data-ch-saved="warnings-24h"]')).toBeNull();
		expect(JSON.parse(stored.get('clickhouse:views')!).map((v: { id: string }) => v.id)).toEqual(['errors-24h', 'all-6h', 'talos-errors']);
		off();
	});

	it('asks a signed-out visitor to sign in and queries nothing', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['chView']).toBe('unauthenticated');
		expect(calls.stats).toHaveLength(0);
		off();
	});

	it('reads the firing alerts again for a new range', async () => {
		const root = page();
		const { d, calls } = deps();
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		(root.querySelector('[data-ch-range="1h"]') as HTMLElement).click();
		await flush();
		expect(calls.alerts).toEqual([360, 60]);
		off();
	});

	it('writes dashes, not the last range\'s counts, when the new range fails', async () => {
		const root = page();
		const { d } = deps({
			stats: async (_t, minutes) => {
				if (minutes === 60) throw new Error('ClickHouse stats: HTTP 504');
				return STATS;
			},
		});
		const off = bindClickHouse(root, d, async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.querySelector('[data-ch-tile="error"] [data-v]')!.textContent).toBe('177');
		(root.querySelector('[data-ch-range="1h"]') as HTMLElement).click();
		await flush();
		for (const id of ['total', 'error', 'warn', 'ns', 'svc'])
			expect(root.querySelector(`[data-ch-tile="${id}"] [data-v]`)!.textContent).toBe('—');
		expect(root.querySelector<HTMLElement>('[data-ch-tile="error"] [data-d]')!.hidden).toBe(true);
		expect(root.querySelector('[data-ch-mix-n="error"]')!.textContent).toBe('—');
		off();
	});
});
