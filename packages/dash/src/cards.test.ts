import { describe, expect, it } from 'vitest';
import {
	AppHealthCodes,
	AppSyncCodes,
	ServiceStatusCodes,
} from '@kbve/proto/platform-schema';
import {
	CARD_FACES,
	cardView,
	deploymentsStatus,
	loadTone,
	settled,
	statusLabel,
	type CardId,
	type CardView,
	type Deployments,
	type GameOpsReading,
	type Monitor,
} from './index';

const deployments = (degraded: string[], total = 9): Deployments => ({
	total,
	healthy: total - degraded.length,
	synced: total,
	out_of_sync: 0,
	degraded: degraded.length,
	progressing: 0,
	attention: degraded.map((name) => ({
		name,
		namespace: name,
		health: AppHealthCodes.APP_HEALTH_DEGRADED,
		sync: AppSyncCodes.APP_SYNC_SYNCED,
	})),
	status: ServiceStatusCodes.SERVICE_STATUS_OK,
	generated_at: 0,
});

const cluster = (m: Partial<Monitor>): Monitor => ({
	nodes: 1,
	cpuPercent: 72.5,
	cpuNodes: 1,
	memoryPercent: 91,
	memoryNodes: 1,
	pods: 196,
	namespaces: 41,
	peers: 6,
	hosts: [{ name: 'talos', os: 'Talos', loads: [] }],
	status: 'ok',
	...m,
});

const values = (v: CardView) => v.metrics.map((m) => m.value);

const seen = (v: CardView) =>
	v.metrics.map((m) => [m.label, `${m.value}${m.unit ?? ''}`, m.tone]);

describe('the Cluster card', () => {
	it('reads nodes, load and pods, toned by load', () => {
		const v = cardView('grafana', 'ok', cluster({}));
		expect(seen(v)).toEqual([
			['Nodes', '1', undefined],
			['CPU', '72.5%', 'warn'],
			['Memory', '91%', 'bad'],
			['Pods', '196', undefined],
			['Namespaces', '41', undefined],
			['WireGuard peers', '6', undefined],
		]);
		expect(v.extra).toEqual({
			kind: 'nodes',
			items: [{ name: 'talos', os: 'Talos', loads: [] }],
		});
	});

	it('dashes a load no node reported, with no unit or tone', () => {
		const v = cardView('grafana', 'ok', cluster({ cpuPercent: null }));
		expect(seen(v)[1]).toEqual(['CPU', '—', undefined]);
	});

	it('dashes counts it has no source for', () => {
		const v = cardView(
			'grafana',
			'unavailable',
			cluster({ namespaces: null, peers: null }),
		);
		expect(seen(v).slice(4)).toEqual([
			['Namespaces', '—', undefined],
			['WireGuard peers', '—', undefined],
		]);
	});

	it('holds one empty node wherever there is none to show', () => {
		const views = [
			cardView('grafana', 'loading', null),
			cardView('grafana', 'unavailable', null),
			cardView('grafana', 'unavailable', cluster({ hosts: [] })),
		];
		for (const { extra } of views) {
			if (extra?.kind !== 'nodes') throw new Error('no nodes row');
			expect(extra.items).toHaveLength(1);
			expect(extra.items[0].loads.map((l) => [l.label, l.text])).toEqual([
				['CPU', '—'],
				['Memory', '—'],
				['Disk', '—'],
			]);
		}
	});
});

describe('the Deployments card', () => {
	it('is green only when every app is healthy and synced', () => {
		const v = cardView('argo', 'ok', deployments([]));
		expect(seen(v)).toEqual([
			['Apps', '9', undefined],
			['Healthy', '9', 'ok'],
			['Synced', '9', 'ok'],
			['Out of sync', '0', 'muted'],
			['Degraded', '0', 'muted'],
		]);
		expect(v.extra).toBeUndefined();
	});

	it('names five degraded apps and says there are more', () => {
		const v = cardView(
			'argo',
			'degraded',
			deployments(['a', 'b', 'c', 'd', 'e', 'f']),
		);
		expect(seen(v)[1]).toEqual(['Healthy', '3', 'warn']);
		expect(seen(v)[4]).toEqual(['Degraded', '6', 'bad']);
		expect(v.extra).toEqual({
			kind: 'notes',
			items: [{ text: 'Degraded: a, b, c, d, e, …', tone: 'bad' }],
		});
	});
});

describe('the Deployments card on an Argo answer it cannot vouch for', () => {
	const unread = (names: string[], d: Deployments): Deployments => ({
		...d,
		healthy: d.healthy - names.length,
		synced: d.synced - names.length,
		attention: names.map((name) => ({
			name,
			namespace: name,
			health: AppHealthCodes.APP_HEALTH_UNKNOWN,
			sync: AppSyncCodes.APP_SYNC_UNKNOWN,
		})),
	});

	it('dashes every figure and is Unavailable when Argo listed no app', () => {
		const d = deployments([], 0);
		expect(deploymentsStatus(d)).toBe('unavailable');
		expect(values(cardView('argo', 'unavailable', d))).toEqual(['—', '—', '—', '—', '—']);
	});

	it('says how many apps have a health and a sync state when some do not', () => {
		const d = unread(['a', 'b'], deployments([]));
		expect(deploymentsStatus(d)).toBe('degraded');
		const v = cardView('argo', 'degraded', d);
		expect(v.partial).toEqual(['Health read: 7 of 9 apps', 'Sync read: 7 of 9 apps']);
		expect(seen(v)).toEqual([
			['Apps', '9', undefined],
			['Healthy', '7', 'warn'],
			['Synced', '7', 'warn'],
			['Out of sync', '0', 'muted'],
			['Degraded', '0', 'muted'],
		]);
	});

	it('dashes what it knows of no app, and keeps the count of apps', () => {
		const d = unread(['a', 'b'], deployments([], 2));
		expect(deploymentsStatus(d)).toBe('unavailable');
		expect(values(cardView('argo', 'unavailable', d))).toEqual([2, '—', '—', '—', '—']);
	});
});

describe('the GameOps card', () => {
	const fleet = (over: Partial<GameOpsReading>): GameOpsReading => ({
		up: 4,
		games: 4,
		players: 0,
		playersRead: { read: 3, of: 3 },
		restarts: 0,
		restartsRead: { read: 5, of: 5 },
		troubled: [],
		...over,
	});

	it('shows a true zero as zero', () => {
		const v = cardView('gameops', 'ok', fleet({}));
		expect(v.partial).toBeUndefined();
		expect(seen(v).slice(2)).toEqual([
			['Players', '0', 'info'],
			['Restarts', '0', 'muted'],
		]);
	});

	it('dashes restarts and players nothing answered for', () => {
		const v = cardView(
			'gameops',
			'ok',
			fleet({
				players: null,
				playersRead: { read: 0, of: 3 },
				restarts: null,
				restartsRead: { read: 0, of: 5 },
			}),
		);
		expect(seen(v).slice(2)).toEqual([
			['Players', '—', 'info'],
			['Restarts', '—', 'muted'],
		]);
	});

	it('says how many games and pods its sums cover', () => {
		const v = cardView(
			'gameops',
			'ok',
			fleet({
				players: 3,
				playersRead: { read: 1, of: 3 },
				restarts: 2,
				restartsRead: { read: 4, of: 5 },
			}),
		);
		expect(v.partial).toEqual(['Players read: 1 of 3 games', 'Restarts read: 4 of 5 pods']);
		expect(seen(v).slice(2)).toEqual([
			['Players', '3', 'info'],
			['Restarts', '2', 'warn'],
		]);
	});
});

describe('the Frontend health card', () => {
	it('calls a full page of issues a lower bound, still in red', () => {
		const t = { issues: 200, events: 1450, lcp: null, inp: null };
		expect(seen(cardView('telemetry', 'ok', { ...t, capped: true })).slice(0, 2)).toEqual([
			['Issues', '200+', 'bad'],
			['Events', '1,450+', undefined],
		]);
		expect(seen(cardView('telemetry', 'ok', { ...t, capped: false })).slice(0, 2)).toEqual([
			['Issues', '200', 'bad'],
			['Events', '1,450', undefined],
		]);
	});
});

describe('the weekly-feed cards', () => {
	const at = { generated_at: '' };

	it('dash each figure the feed left out', () => {
		expect(
			values(
				cardView('security', 'unavailable', {
					...at, critical: null, high: 1, medium: 2, low: 0, total: null,
				}),
			),
		).toEqual(['—', 1, 2, '—']);
		expect(
			values(
				cardView('releases', 'ok', {
					...at, total: 9, waiting: null, tagPending: null, unreleased: 0, behind: null,
				}),
			),
		).toEqual([9, '—', '—', 0]);
		expect(
			values(
				cardView('deps', 'ok', { ...at, total: 9, major: null, node: null, rust: 0 }),
			),
		).toEqual([9, '—', '—', 0]);
	});

	it('dashes a board column the feed left out, and what it would add to', () => {
		const board = (columns: Record<string, number>, total_items: number | null) =>
			values(cardView('kanban', 'ok', { ...at, total_items, columns }));
		expect(board({ Done: 3, Todo: 1, Theory: 0, Backlog: 0, Error: 0 }, 5)).toEqual([
			5, 3, 1, 0, 0, 0, 1,
		]);
		expect(board({ Done: 3, Todo: 1, Backlog: 0 }, 5)).toEqual([5, 3, 1, '—', 0, '—', '—']);
		expect(board({ Done: 3, Theory: 0, Backlog: 0, Error: 0 }, null)).toEqual([
			'—', 3, '—', 0, 0, 0, '—',
		]);
	});
});

describe('cardView', () => {
	const ids = Object.keys(CARD_FACES) as CardId[];

	it('stands counts at zero while loading and dashes them once unreachable', () => {
		for (const id of ids) {
			const { slots } = CARD_FACES[id];
			const loading = cardView(id, 'loading', null);
			const gone = cardView(id, 'unavailable', null);
			expect(loading.metrics.map((m) => m.value), id).toEqual(
				slots.map((s) => (s.text ? '—' : 0)),
			);
			expect(gone.metrics.map((m) => m.value), id).toEqual(
				slots.map(() => '—'),
			);
			expect(loading.metrics.map((m) => m.label), id).toEqual(
				slots.map((s) => s.label),
			);
		}
	});

	it('keeps the last values through a refresh', () => {
		const d = deployments(['a']);
		expect(cardView('argo', 'loading', d)).toEqual(cardView('argo', 'ok', d));
	});

	it('carries text as it came, for the caller to escape', () => {
		const v = cardView('edge', 'degraded', {
			operational: 2,
			total: 3,
			sweepMs: 10,
			failed: ['<b>'],
		});
		expect(v.extra).toEqual({
			kind: 'notes',
			items: [{ text: 'Failing: <b>', tone: 'bad' }],
		});
	});
});

describe('settled', () => {
	it('gives the kanban bar its non-empty columns only', () => {
		const s = settled('kanban', {
			generated_at: '',
			total_items: 5,
			columns: { Done: 3, Todo: 1, Backlog: 0, Theory: 0, Error: 0 },
		});
		expect(s.readings.map((r) => r.value)).toEqual([5, 3, 1, 0, 0, 0, 1]);
		expect(s.extra).toEqual({
			kind: 'shares',
			parts: [
				{ name: 'Done', count: 3 },
				{ name: 'Todo', count: 1 },
			],
		});
	});

	it('scopes repo counts summed over one page', () => {
		const s = settled('forgejo', {
			totalRepos: 50,
			totalExact: false,
			sampledRepos: 50,
			publicRepos: 40,
			privateRepos: 10,
			mirrors: 2,
			openIssues: 1,
			openPRs: 0,
		});
		expect(s.readings[0].value).toBe('50+');
		expect(s.readings[3].label).toBe('Issues (newest 50)');
	});
});

describe('labels and thresholds', () => {
	it('changes tone at 70 and 85 percent', () => {
		expect([69.9, 70, 84.9, 85].map(loadTone)).toEqual([
			'ok',
			'warn',
			'warn',
			'bad',
		]);
	});

	it('names a status once for both apps', () => {
		expect(statusLabel('ok')).toBe('Operational');
		expect(statusLabel('unavailable')).toBe('Unavailable');
	});
});
