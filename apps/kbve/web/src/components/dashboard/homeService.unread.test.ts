// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CARDS, cardView, type CardId } from './homeCards';

vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: () => ({ getSession: async () => ({ session: { access_token: 'tok' } }) }),
	resolveStaffFlag: vi.fn(),
	SUPABASE_URL: 'https://sb.test',
	SUPABASE_ANON_KEY: 'anon',
}));
vi.mock('@/lib/dashProxyBase', () => ({ DASH_PROXY_BASE: '/dash' }));
vi.mock('@kbve/droid/state/toasts', () => ({ addToast: vi.fn() }));
vi.mock('@kbve/droid/state/auth', () => ({
	$auth: { get: () => ({ tone: 'auth', flags: 0b1000, id: 'u' }), subscribe: vi.fn() },
	AuthFlags: { STAFF: 0b1000 },
	hasAuthFlag: (f: number, b: number) => (f & b) === b,
}));

const now = () => new Date().toISOString();
let answers: Record<string, object>;

beforeEach(() => {
	localStorage.clear();
	vi.resetModules();
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string) => {
			const hit = Object.keys(answers).find((k) => String(url).includes(k));
			return hit ? Response.json(answers[hit]) : new Response('', { status: 503 });
		}),
	);
});

async function card(id: CardId, path: string, body: object) {
	answers = { [path]: body };
	return cardAfter(id);
}

async function cardAfter(id: CardId) {
	const { homeService: s } = await import('./homeService');
	await s.fetchAll();
	const { data, status } = {
		vm: { data: s.$vm, status: s.$vmStatus },
		graph: { data: s.$graph, status: s.$graphStatus },
		security: { data: s.$security, status: s.$securityStatus },
		kanban: { data: s.$kanban, status: s.$kanbanStatus },
		releases: { data: s.$releases, status: s.$releasesStatus },
		deps: { data: s.$deps, status: s.$depsStatus },
		telemetry: { data: s.$telemetry, status: s.$telemetryStatus },
		clickhouse: { data: s.$clickhouse, status: s.$clickhouseStatus },
	}[id as string]!;
	const view = cardView(CARDS.find((c) => c.id === id)!, status.get(), data.get());
	return { status: status.get(), values: view.metrics.map((m) => m.value) };
}

const dashes = (n: number) => Array(n).fill('—');

describe('the Virtual Machines card', () => {
	const vms = (body: object) => card('vm', '/virtualmachines', body);

	it('is Unavailable when the answer has no list', async () => {
		expect(await vms({ kind: 'Status' })).toEqual({ status: 'unavailable', values: dashes(3) });
	});

	it('shows zero for an empty list', async () => {
		expect(await vms({ items: [] })).toEqual({ status: 'ok', values: [0, 0, 0] });
	});
});

describe('the Dependency Graph card', () => {
	const graph = (body: object) => card('graph', '/graphify/projects.json', body);

	it('is Unavailable when the file has no projects', async () => {
		expect(await graph({})).toEqual({ status: 'unavailable', values: dashes(4) });
		vi.resetModules();
		expect(await graph({ graph: { nodes: {} } })).toEqual({ status: 'unavailable', values: dashes(4) });
	});

	it('counts the projects it has', async () => {
		expect(await graph({ graph: { nodes: { a: { type: 'library' } } } })).toEqual({
			status: 'ok',
			values: [1, 0, 1, 0],
		});
	});
});

describe('the weekly-feed cards', () => {
	it('Security cannot be Operational without its critical count', async () => {
		expect(
			await card('security', 'security.json', { generated_at: now(), summary: { high: 1, medium: 2 } }),
		).toEqual({ status: 'unavailable', values: ['—', 1, 2, '—'] });
	});

	it('Security cannot be Operational without its high count', async () => {
		expect(
			await card('security', 'security.json', { generated_at: now(), summary: { critical: 0, medium: 2 } }),
		).toEqual({ status: 'unavailable', values: [0, '—', 2, '—'] });
	});

	it('a feed dated in the future is stale', async () => {
		const generated_at = new Date(Date.now() + 30 * 24 * 60 * 60 * 1000).toISOString();
		answers = {
			'security.json': { generated_at, summary: { critical: 0, high: 0, medium: 0, low: 0, info: 0 } },
			'releases.json': { generated_at, total: 9, summary: {} },
		};
		expect((await cardAfter('security')).status).toBe('stale');
		expect((await cardAfter('releases')).status).toBe('stale');
	});

	it('Security shows its true zeros', async () => {
		expect(
			await card('security', 'security.json', {
				generated_at: now(),
				summary: { critical: 0, high: 0, medium: 0, low: 0, info: 0 },
			}),
		).toEqual({ status: 'ok', values: [0, 0, 0, 0] });
	});

	it('Project Board is Unavailable without its summary', async () => {
		expect(
			await card('kanban', 'kanban.json', { generated_at: now(), project: { total_items: 4 } }),
		).toEqual({ status: 'unavailable', values: dashes(7) });
	});

	it('Project Board dashes a missing total', async () => {
		const { values } = await card('kanban', 'kanban.json', {
			generated_at: now(),
			summary: { Theory: 0, Todo: 1, Backlog: 0, Error: 0, Done: 3 },
		});
		expect(values).toEqual(['—', 3, 1, 0, 0, 0, '—']);
	});

	it('Release Radar and Dependencies dash what the feed left out', async () => {
		answers = {
			'releases.json': { generated_at: now(), total: 9, summary: { 'tag-pending': 0 } },
			'deps.json': { generated_at: now(), total: 9, node: { count: 0 } },
		};
		expect((await cardAfter('releases')).values).toEqual([9, '—', 0, '—']);
		expect((await cardAfter('deps')).values).toEqual([9, '—', 0, '—']);
	});
});

describe('the Frontend health card', () => {
	const telemetry = (groups: object[], perf: object[]) => {
		answers = { '/api/v1/groups': { groups }, '/api/v1/perf': { perf } };
		return cardAfter('telemetry');
	};
	const vital = {
		project: 'astro-kbve', metric: 'lcp', renderer: null, samples: '4', sessions: '1',
		p50: '1', p75: '1200', p95: '3', first_seen: '', last_seen: '',
	};
	const issue = {
		project: 'astro-kbve', fingerprint: 'f', error_type: '', sample_message: '',
		events: '2', sessions: '1', first_seen: '', last_seen: '',
	};

	it('is Unavailable when a day brought neither an error nor a page view', async () => {
		expect(await telemetry([], [])).toEqual({ status: 'unavailable', values: dashes(4) });
	});

	it('shows no issues as zero while page views arrive', async () => {
		expect(await telemetry([], [vital])).toEqual({ status: 'ok', values: [0, '0', '1.20 s', '—'] });
	});

	it('gives lower bounds when the answer is as long as was asked for', async () => {
		const { values } = await telemetry(Array(200).fill(issue), [vital]);
		expect(values.slice(0, 2)).toEqual(['200+', '400+']);
	});
});

describe('the Log Aggregation card', () => {
	it('is Unavailable for an hour without a line', async () => {
		expect(await card('clickhouse', '/clickhouse/v1/stats', { rows: [], count: 0 })).toEqual({
			status: 'unavailable',
			values: dashes(4),
		});
	});
});
