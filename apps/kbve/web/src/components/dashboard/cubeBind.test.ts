// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { bindCube, type CubeDeps } from './cubeBind';
import { CubeHttpError } from './cubeService';
import type { CubeQuery, CubeRow } from './cubeView';

const flush = () => new Promise((r) => setTimeout(r, 0));
const settle = async () => {
	for (let i = 0; i < 6; i++) await flush();
};

const stat = (k: string) => `<span data-cb-stat="${k}"></span><span data-cb-stat-note="${k}"></span><div data-cb-stat-cell="${k}"></div>`;
const rank = (k: string) => `<div data-cb-part="${k}" data-state="loading"><ol data-cb-rank="${k}"></ol><p data-cb-msg></p></div>`;
const chart = (k: string) => `<div data-cb-part="${k}" data-state="loading"><div data-cb-chart="${k}"></div><p data-cb-msg></p></div>`;

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-cube data-cb-view="loading">
		<button data-cb-range="24h" aria-pressed="false"></button>
		<button data-cb-range="7d" aria-pressed="true"></button>
		<span data-cb-updated></span><button data-cb-refresh disabled></button>
		<p data-cb-trend-value></p><p data-cb-trend-note></p><div data-cb-spark></div>
		${['errors', 'rate', 'users', 'delta'].map(stat).join('')}
		<p data-cb-logs-sub></p><ul data-cb-legend></ul>
		${chart('logs')}${rank('services')}${rank('namespaces')}${rank('players')}${chart('signups')}
	</div>`;
	return document.querySelector('[data-cube]')!;
}

const NOW = new Date(2026, 10, 22, 12).getTime();
const month = (m: number) => `2026-${String(m).padStart(2, '0')}-01T00:00:00.000`;

function answer(q: CubeQuery): CubeRow[] {
	const dim = q.dimensions?.[0];
	if (q.measures?.[0] === 'pg_users.count')
		return [
			{ 'pg_users.created_at.month': month(10), 'pg_users.count': 10 },
			{ 'pg_users.created_at.month': month(11), 'pg_users.count': 18 },
		];
	if (dim === 'ch_logs.level') {
		const g = q.timeDimensions![0]!.granularity;
		return [
			{ [`ch_logs.timestamp.${g}`]: '2026-11-21T00:00:00.000', 'ch_logs.level': 'info', 'ch_logs.count': 90 },
			{ [`ch_logs.timestamp.${g}`]: '2026-11-21T00:00:00.000', 'ch_logs.level': 'error', 'ch_logs.count': 10 },
		];
	}
	if (dim === 'ch_logs.service') return [{ 'ch_logs.service': 'axum-kbve', 'ch_logs.count': 60 }];
	if (dim === 'ch_logs.pod_namespace') return [{ 'ch_logs.pod_namespace': 'kbve', 'ch_logs.count': 100 }];
	return [];
}

function deps(over: Partial<CubeDeps> = {}) {
	const mountColumns = vi.fn((host: HTMLElement) => {
		host.innerHTML = '<svg></svg>';
		return () => host.replaceChildren();
	});
	const load = vi.fn(async (_t: string, q: CubeQuery) => answer(q));
	const d: CubeDeps = {
		token: async () => 't',
		load,
		chart: async () => ({ mountColumns }),
		now: () => NOW,
		timezone: () => 'UTC',
		...over,
	};
	return { d, load, mountColumns };
}

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	await settle();
};

const q = (root: HTMLElement, s: string) => root.querySelector<HTMLElement>(s)!;

describe('bindCube', () => {
	beforeEach(() => {
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('shows an ellipsis before the first answer', () => {
		const root = page();
		const off = bindCube(root, deps().d, async () => {});
		expect(q(root, '[data-cb-stat="errors"]').textContent).toBe('…');
		expect(q(root, '[data-cb-trend-value]').textContent).toBe('…');
		expect(q(root, '[data-cb-part="logs"]').dataset['state']).toBe('loading');
		off();
	});

	it('fills the stats, trend, ranks and charts once a staff session settles', async () => {
		const root = page();
		const { d, load, mountColumns } = deps();
		const off = bindCube(root, d, async () => {});
		await signIn();
		expect(root.dataset['cbView']).toBe('ready');
		expect(load).toHaveBeenCalledTimes(5);
		expect(q(root, '[data-cb-stat="errors"]').textContent).toBe('10');
		expect(q(root, '[data-cb-stat="rate"]').textContent).toBe('10.0%');
		expect(q(root, '[data-cb-stat="users"]').textContent).toBe('28');
		expect(q(root, '[data-cb-stat="delta"]').textContent).toBe('+8');
		expect(q(root, '[data-cb-stat-cell="errors"]').dataset['tone']).toBe('crit');
		expect(q(root, '[data-cb-trend-value]').textContent).toBe('18');
		expect(q(root, '[data-cb-trend-note]').textContent).toMatch(/^8 ahead of all of Oct/);
		expect(q(root, '[data-cb-spark]').innerHTML).toContain('cb-spark__line');
		expect(q(root, '[data-cb-rank="services"]').textContent).toContain('axum-kbve');
		expect(q(root, '[data-cb-legend]').textContent).toContain('error');
		expect(q(root, '[data-cb-logs-sub]').textContent).toBe('By level, per day, in the last 7 days.');
		expect(q(root, '[data-cb-part="logs"]').dataset['state']).toBe('full');
		expect(mountColumns).toHaveBeenCalledTimes(2);
		expect(q(root, '[data-cb-updated]').textContent).toMatch(/^Updated /);
		off();
	});

	it('says plainly when a ranking has nothing in it', async () => {
		const root = page();
		const off = bindCube(root, deps().d, async () => {});
		await signIn();
		const players = q(root, '[data-cb-part="players"]');
		expect(players.dataset['state']).toBe('empty');
		expect(players.querySelector('[data-cb-msg]')!.textContent).toBe('No player snapshots recorded.');
		off();
	});

	it('a range change asks again by the hour and keeps the all-time parts', async () => {
		const root = page();
		const { d, load } = deps();
		const off = bindCube(root, d, async () => {});
		await signIn();
		load.mockClear();
		q(root, '[data-cb-range="24h"]').click();
		expect(q(root, '[data-cb-range="24h"]').getAttribute('aria-pressed')).toBe('true');
		expect(q(root, '[data-cb-part="logs"]').dataset['state']).toBe('loading');
		expect(q(root, '[data-cb-stat="users"]').textContent).toBe('28');
		await settle();
		const logsQuery = load.mock.calls.map((c) => c[1]).find((x) => x.dimensions?.[0] === 'ch_logs.level')!;
		expect(logsQuery.timeDimensions![0]).toMatchObject({ dateRange: 'last 24 hours', granularity: 'hour' });
		expect(q(root, '[data-cb-logs-sub]').textContent).toBe('By level, per hour, in the last 24 hours.');
		off();
	});

	it('one failing query marks only its own cell', async () => {
		const root = page();
		const { d } = deps({
			load: async (_t, query) => {
				if (query.dimensions?.[0] === 'pg_mc_player.player_name') throw new Error("Cube 'pg_mc_player' not found");
				return answer(query);
			},
		});
		const off = bindCube(root, d, async () => {});
		await signIn();
		const players = q(root, '[data-cb-part="players"]');
		expect(players.dataset['state']).toBe('error');
		expect(players.textContent).toContain("Cube 'pg_mc_player' not found");
		expect(q(root, '[data-cb-part="services"]').dataset['state']).toBe('full');
		off();
	});

	it('a failed signups query writes a dash, not a zero', async () => {
		const root = page();
		const { d } = deps({
			load: async (_t, query) => {
				if (query.measures?.[0] === 'pg_users.count') throw new Error('HTTP 502');
				return answer(query);
			},
		});
		const off = bindCube(root, d, async () => {});
		await signIn();
		expect(q(root, '[data-cb-stat="users"]').textContent).toBe('—');
		expect(q(root, '[data-cb-trend-value]').textContent).toBe('—');
		off();
	});

	it('gates a refused account and a guest', async () => {
		const root = page();
		const off = bindCube(
			root,
			deps({ load: async () => { throw new CubeHttpError(403); } }).d,
			async () => {},
		);
		await signIn();
		expect(root.dataset['cbView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['cbView']).toBe('unauthenticated');
		off();
	});

	it('a failed refresh keeps every figure and says how old it is', async () => {
		const root = page();
		let fail = false;
		let now = NOW;
		const { d, mountColumns } = deps({
			now: () => now,
			load: async (_t, query) => {
				if (fail && query.dimensions?.[0] !== 'ch_logs.pod_namespace') throw new Error('HTTP 502');
				return answer(query);
			},
		});
		const off = bindCube(root, d, async () => {});
		await signIn();
		const read = q(root, '[data-cb-updated]').textContent!.replace('Updated ', '');
		fail = true;
		now = NOW + 30 * 60_000;
		q(root, '[data-cb-refresh]').click();
		await settle();

		const note = `Not refreshed since ${read} (HTTP 502).`;
		for (const p of ['logs', 'signups', 'services']) {
			const cell = q(root, `[data-cb-part="${p}"]`);
			expect(cell.dataset['state'], p).toBe('full');
			expect(cell.hasAttribute('data-stale'), p).toBe(true);
			expect(cell.querySelector('[data-cb-msg]')!.textContent, p).toBe(note);
		}
		expect(q(root, '[data-cb-chart="logs"]').innerHTML).toContain('<svg');
		expect(mountColumns).toHaveBeenCalledTimes(2);
		expect(q(root, '[data-cb-rank="services"]').textContent).toContain('axum-kbve');
		expect(q(root, '[data-cb-part="players"] [data-cb-msg]').textContent).toBe(`No player snapshots recorded. ${note}`);
		for (const s of ['errors', 'rate', 'users', 'delta'])
			expect(q(root, `[data-cb-stat-note="${s}"]`).textContent, s).toContain(note);
		expect(q(root, '[data-cb-stat="errors"]').textContent).toBe('10');
		expect(q(root, '[data-cb-trend-note]').textContent).toContain(note);
		expect(q(root, '[data-cb-part="namespaces"]').hasAttribute('data-stale')).toBe(false);

		fail = false;
		q(root, '[data-cb-refresh]').click();
		await settle();
		expect(q(root, '[data-cb-part="logs"]').hasAttribute('data-stale')).toBe(false);
		expect(q(root, '[data-cb-part="logs"] [data-cb-msg]').textContent).toBe('');
		expect(q(root, '[data-cb-stat-note="errors"]').textContent).not.toContain('Not refreshed');
		off();
	});

	it('a new range that fails shows no figures from the old one', async () => {
		const root = page();
		let fail = false;
		const { d } = deps({
			load: async (_t, query) => {
				if (fail) throw new Error('HTTP 502');
				return answer(query);
			},
		});
		const off = bindCube(root, d, async () => {});
		await signIn();
		fail = true;
		q(root, '[data-cb-range="24h"]').click();
		await settle();
		expect(q(root, '[data-cb-part="logs"]').dataset['state']).toBe('error');
		expect(q(root, '[data-cb-chart="logs"]').innerHTML).toBe('');
		expect(q(root, '[data-cb-stat="errors"]').textContent).toBe('—');
		off();
	});

	it('holds nothing over from one account to the next', async () => {
		const root = page();
		let fail = false;
		const { d } = deps({
			load: async (_t, query) => {
				if (fail) throw new Error('HTTP 502');
				return answer(query);
			},
		});
		const off = bindCube(root, d, async () => {});
		await signIn();
		fail = true;
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await settle();
		expect(q(root, '[data-cb-part="logs"]').dataset['state']).toBe('error');
		off();
	});

	it('refresh asks again', async () => {
		const root = page();
		const { d, load } = deps();
		const off = bindCube(root, d, async () => {});
		await signIn();
		load.mockClear();
		q(root, '[data-cb-refresh]').click();
		await settle();
		expect(load).toHaveBeenCalledTimes(5);
		off();
	});
});
