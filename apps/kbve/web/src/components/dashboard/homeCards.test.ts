import { esc } from './html';
import { describe, it, expect } from 'vitest';
import {
	BANNER_SERVICES,
	CARDS,
	cardBodyHtml,
	overallStatus,
	pendingBodyHtml,
	type CardId,
} from './homeCards';
import { AppHealthCodes, AppSyncCodes } from '@kbve/proto/platform-schema';

/** A kbve.platform.v1.Deployments of five apps, the named ones degraded. */
function deployments(degraded: string[] = []) {
	return {
		total: 5,
		healthy: 5 - degraded.length,
		synced: 5,
		out_of_sync: 0,
		degraded: degraded.length,
		progressing: 0,
		attention: degraded.map((name) => ({
			name,
			namespace: name,
			health: AppHealthCodes.APP_HEALTH_DEGRADED,
			sync: AppSyncCodes.APP_SYNC_SYNCED,
		})),
		status: degraded.length ? 2 : 1,
		generated_at: 0,
	};
}

const card = (id: CardId) => CARDS.find((c) => c.id === id)!;

const labels = (html: string) =>
	[...html.matchAll(/class="svc-metric__label" data-l>([^<]*)</g)].map(
		(m) => m[1],
	);

const SAMPLES: Record<CardId, unknown> = {
	grafana: {
		nodes: 1,
		cpuPercent: null,
		memoryPercent: 40,
		pods: 0,
		namespaces: 2,
		peers: null,
		hosts: [],
		status: 'ok',
	},
	argo: deployments(),
	gameops: {
		up: 5,
		games: 5,
		players: null,
		counted: [],
		playersRead: { read: 0, of: 3 },
		restarts: 0,
		restartsRead: { read: 7, of: 7 },
		memory: null,
		troubled: [],
	},
	vm: { running: 1, stopped: 0, total: 1 },
	forgejo: {
		totalRepos: 9,
		totalExact: false,
		sampledRepos: 5,
		publicRepos: 4,
		privateRepos: 1,
		mirrors: 0,
		openIssues: 0,
		openPRs: 0,
	},
	edge: { operational: 3, total: 3, sweepMs: 5 },
	clickhouse: { totalLogs: 10, errors: 0, warns: 0, namespaces: 2 },
	telemetry: { issues: 2, events: 14, capped: false, lcp: 1840, inp: null },
	security: { critical: 0, high: 0, medium: 0, total: 0 },
	kanban: {
		generated_at: '',
		total_items: 1,
		columns: { Done: 1, Todo: 0, Theory: 0, Backlog: 0, Error: 0 },
	},
	report: {
		generated_at: '',
		node: '1',
		moon: '1',
		pnpm: '1',
		os: '',
		totalFiles: 1,
		totalLines: 1,
		topLanguages: [],
	},
	releases: {
		generated_at: '',
		total: 1,
		waiting: 0,
		tagPending: 0,
		unreleased: 0,
		behind: 0,
	},
	deps: { generated_at: '', total: 0, major: 0, node: 0, rust: 0 },
	graph: { totalProjects: 1, apps: 1, libs: 0, tools: 0 },
};

describe('homeCards', () => {
	it('has one frame per service and unique ids', () => {
		const ids = CARDS.map((c) => c.id);
		expect(new Set(ids).size).toBe(ids.length);
		expect(ids).toHaveLength(14);
	});

	it('gates exactly the infrastructure cards behind staff', () => {
		expect(
			CARDS.filter((c) => c.staff)
				.map((c) => c.id)
				.sort(),
		).toEqual([
			'argo',
			'clickhouse',
			'edge',
			'forgejo',
			'gameops',
			'grafana',
			'telemetry',
			'vm',
		]);
	});

	it('gates the same services in the banner as on the cards', () => {
		for (const s of BANNER_SERVICES) {
			expect(!!s.staff).toBe(!!card(s.id).staff);
		}
	});

	it('stands every count at zero until data arrives', () => {
		const html = pendingBodyHtml(card('edge'));
		expect(labels(html)).toEqual(['Functions', 'Operational', 'Sweep time']);
		expect(html.match(/data-v>0</g)).toHaveLength(3);
		expect(html).not.toContain('>—<');
		expect(cardBodyHtml(card('edge'), 'loading', null)).toBe(html);
	});

	it('waits under a dash where a slot holds words, not a count', () => {
		const gameops = pendingBodyHtml(card('gameops'));
		expect(gameops.match(/data-v>0</g)).toHaveLength(3);
		expect(gameops.match(/data-v>—</g)).toHaveLength(1);
		const report = pendingBodyHtml(card('report'));
		expect(report.match(/data-v>—</g)).toHaveLength(3);
	});

	it('writes dashes, never zeros, when a settled card has no data', () => {
		const html = cardBodyHtml(card('security'), 'unavailable', null);
		expect(html.match(/data-v>—</g)).toHaveLength(4);
		expect(html).not.toMatch(/data-v>0</);
	});

	it('keeps the last values through a refresh', () => {
		const data = { critical: 0, high: 1, medium: 16, total: 63 };
		expect(cardBodyHtml(card('security'), 'loading', data)).toBe(
			cardBodyHtml(card('security'), 'ok', data),
		);
	});

	it('settles into the same slots it painted while loading', () => {
		for (const [id, data] of Object.entries(SAMPLES) as [CardId, unknown][]) {
			const c = card(id);
			const settled = labels(cardBodyHtml(c, 'ok', data)).map((l) =>
				l.replace(/ \(newest \d+\)$/, ''),
			);
			expect(settled, id).toEqual(c.slots.map((s) => s.label));
			expect(labels(pendingBodyHtml(c)), id).toEqual(
				c.slots.map((s) => s.label),
			);
		}
		expect(Object.keys(SAMPLES).sort()).toEqual(CARDS.map((c) => c.id).sort());
	});

	it('renders settled values', () => {
		const html = cardBodyHtml(card('edge'), 'ok', {
			operational: 3,
			total: 4,
			sweepMs: 120,
		});
		expect(html).toContain('>3<');
		expect(html).toContain('>4<');
		expect(html).toContain('120');
		expect(html).toContain('ms');
		expect(html).toContain('Sweep time');
		expect(html).not.toContain('Latency');
	});

	it('names degraded apps only when there are some', () => {
		expect(cardBodyHtml(card('argo'), 'ok', deployments())).not.toContain(
			'Degraded:',
		);
		expect(
			cardBodyHtml(card('argo'), 'ok', deployments(['kilobase'])),
		).toContain('Degraded: kilobase');
	});

	it('draws the kanban column bar only for non-empty columns', () => {
		const data = {
			generated_at: '',
			total_items: 4,
			columns: { Done: 3, Todo: 1, Backlog: 0 },
		};
		const html = cardBodyHtml(card('kanban'), 'ok', data);
		expect(html).toContain('svc-bar');
		expect(html).toContain('Todo 1');
		expect(html).not.toContain('Backlog 0');
	});

	it('splits kanban into active, theory and backlog and names the gap', () => {
		const html = cardBodyHtml(card('kanban'), 'ok', {
			generated_at: '',
			total_items: 12,
			columns: { Done: 5, Todo: 2, Review: 1, Theory: 2, Backlog: 1 },
		});
		expect(html).toContain(
			'>3</span><span class="svc-metric__unit" data-u hidden></span></div><div class="svc-metric__label" data-l>Active<',
		);
		expect(html).toContain('>Theory<');
		expect(html).toContain('>Backlog<');
		expect(html).toContain('>No status<');
	});

	it('shows a lower bound when the repo total is unknown', () => {
		const f = {
			totalRepos: 50,
			totalExact: false,
			sampledRepos: 50,
			publicRepos: 40,
			privateRepos: 10,
			mirrors: 2,
			openIssues: 1,
			openPRs: 0,
		};
		const html = cardBodyHtml(card('forgejo'), 'ok', f);
		expect(html).toContain('50+');
		expect(html).toContain('Issues (newest 50)');
		const exact = cardBodyHtml(card('forgejo'), 'ok', {
			...f,
			totalRepos: 50,
			totalExact: true,
		});
		expect(exact).not.toContain('50+');
		expect(exact).not.toContain('newest');
	});

	it('names the games that are not fully up on the GameOps card', () => {
		const html = cardBodyHtml(card('gameops'), 'degraded', {
			up: 3,
			games: 5,
			players: 2,
			counted: ['Minecraft'],
			playersRead: { read: 1, of: 3 },
			restarts: 1,
			restartsRead: { read: 7, of: 7 },
			memory: 1024,
			troubled: [
				{ name: 'RareIcon', state: 'down', down: ['World server'] },
				{ name: 'Minecraft', state: 'partial', down: ['Lobby'] },
			],
		});
		expect(html).toContain('RareIcon down');
		expect(html).toContain('Minecraft: Lobby down');
		expect(html).toContain('>Games up<');
	});

	it('says how much of the fleet a sum covers, ahead of the troubled games', () => {
		const html = cardBodyHtml(card('gameops'), 'degraded', {
			...(SAMPLES.gameops as object),
			players: 3,
			playersRead: { read: 1, of: 3 },
			troubled: [{ name: 'RareIcon', state: 'down', down: ['World server'] }],
		});
		expect(html).toMatch(/Players read: 1 of 3 games.*RareIcon down/);
	});

	it('names failing edge functions and degraded apps', () => {
		expect(
			cardBodyHtml(card('edge'), 'degraded', {
				operational: 2,
				total: 3,
				sweepMs: 10,
				failed: ['mail'],
			}),
		).toContain('Failing: mail');
		expect(
			cardBodyHtml(card('argo'), 'degraded', deployments(['kilobase'])),
		).toContain('Degraded: kilobase');
	});

	it('renders the release and dependency summaries', () => {
		const r = cardBodyHtml(card('releases'), 'ok', {
			generated_at: '',
			total: 98,
			waiting: 7,
			tagPending: 2,
			unreleased: 5,
			behind: 0,
		});
		expect(r).toContain('>98<');
		expect(r).toContain('Tag pending');
		const d = cardBodyHtml(card('deps'), 'stale', {
			generated_at: '',
			total: 403,
			major: 28,
			node: 82,
			rust: 321,
		});
		expect(d).toContain('>403<');
		expect(d).toContain('>cargo<');
	});

	it('keeps public feed cards out of the staff set', () => {
		expect(card('releases').staff).toBeUndefined();
		expect(card('deps').staff).toBeUndefined();
	});

	it('keeps the edge functions to staff', () => {
		expect(card('edge').staff).toBe(true);
	});

	it('escapes values that come from the network', () => {
		const html = cardBodyHtml(card('report'), 'ok', {
			generated_at: '',
			node: '<img src=x onerror=1>',
			moon: '1',
			pnpm: '1',
			os: '',
			totalFiles: 1,
			totalLines: 1,
			topLanguages: [{ name: '<b>', lines: 1 }],
		});
		expect(html).not.toContain('<img');
		expect(html).not.toContain('<b>');
		expect(esc(`a&"'`)).toBe('a&amp;&quot;&#39;');
	});

	it('ranks loading over ok over error over degraded', () => {
		const f = { anyLoading: false, allOk: false, anyError: false };
		expect(overallStatus({ ...f, anyLoading: true, allOk: true }).label).toBe(
			'Checking services...',
		);
		expect(overallStatus({ ...f, allOk: true }).label).toBe(
			'All Systems Operational',
		);
		expect(overallStatus({ ...f, anyError: true }).label).toBe(
			'Service Disruption Detected',
		);
		expect(overallStatus(f).label).toBe('Partial Degradation');
	});
});

describe('the Cluster card', () => {
	const c = card('grafana');
	const host = (name: string) => ({
		name,
		os: 'Talos (v1.14.5)',
		loads: [
			{ label: 'CPU', percent: 25, text: '4.00 of 16.0 cores', tone: 'ok' },
			{ label: 'Memory', percent: 71, text: '46 GiB of 64 GiB', tone: 'warn' },
			{ label: 'Disk', percent: null, text: '—' },
		],
	});
	const html = (hosts: unknown[]) =>
		cardBodyHtml(c, 'ok', { ...(SAMPLES.grafana as object), hosts });

	it('draws every node with its image and bars', () => {
		const out = html([host('talos'), host('<b>')]);
		expect(out).toContain('>talos</span>');
		expect(out).toContain('Talos (v1.14.5)');
		expect(out).toContain('46 GiB of 64 GiB');
		expect(out).toContain('width: 25%');
		expect(out).toContain('width: 0%');
		expect(out).not.toContain('<b>');
	});

	it('paints one node of the same shape before any is read', () => {
		const shape = (s: string) =>
			s.slice(s.indexOf('svc-nodes')).replace(/>[^<]+</g, '><').replace(/ style="[^"]*"/g, '');
		expect(shape(pendingBodyHtml(c))).toBe(shape(html([host('talos')])));
		expect(shape(cardBodyHtml(c, 'unavailable', null))).toBe(shape(pendingBodyHtml(c)));
	});

	it('never counts peers it has no source for', () => {
		expect(html([])).toContain('data-v>—</span><span class="svc-metric__unit" data-u hidden></span></div><div class="svc-metric__label" data-l>WireGuard peers<');
	});
});

describe('the security card', () => {
	it('promises the weekly scan the feed schedule runs', () => {
		const { description } = CARDS.find((c) => c.id === 'security')!;
		expect(description).toBe('Weekly scan of npm and cargo advisories');
	});
});
