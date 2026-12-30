import { NO_NODE, type Monitor, type NodeLoads } from './cluster';
import { appsRead, degradedNames, type Deployments } from './deployments';
import { loadTone, type ServiceStatus } from './status';

export interface EdgeSummary {
	operational: number;
	total: number;
	// Wall time of the whole concurrent sweep, not a per-call latency.
	sweepMs: number;
	failed?: string[];
}

export interface ClickHouseSummary {
	totalLogs: number;
	errors: number;
	warns: number;
	namespaces: number;
}

export interface TelemetrySummary {
	/** Distinct browser errors in the window, and how often they fired. */
	issues: number;
	events: number;
	/** The answer was as long as was asked for, so both are lower bounds. */
	capped: boolean;
	/** kbve.com's p75 in ms, null with no samples in the window. */
	lcp: number | null;
	inp: number | null;
}

// In the weekly feeds' summaries, null is a figure the feed did not carry.
export interface SecuritySummary {
	generated_at: string;
	critical: number | null;
	high: number | null;
	medium: number | null;
	low: number | null;
	total: number | null;
}

export interface KanbanSummary {
	generated_at: string;
	total_items: number | null;
	columns: Record<string, number>;
}

export interface ReportSummary {
	generated_at: string;
	node: string;
	moon: string;
	pnpm: string;
	totalFiles: number;
	totalLines: number;
	topLanguages: Array<{ name: string; lines: number }>;
}

export interface ReleasesSummary {
	generated_at: string;
	total: number | null;
	waiting: number | null;
	tagPending: number | null;
	unreleased: number | null;
	behind: number | null;
}

export interface DepsSummary {
	generated_at: string;
	total: number;
	major: number | null;
	node: number | null;
	rust: number | null;
}

export interface GraphSummary {
	totalProjects: number;
	apps: number;
	libs: number;
	tools: number;
}

export interface VmSummary {
	total: number;
	running: number;
	stopped: number;
}

export interface ForgejoSummary {
	// Exact when X-Total-Count reached us; otherwise a lower bound.
	totalRepos: number;
	totalExact: boolean;
	// Repos the counts below were summed over: one page, not necessarily all.
	sampledRepos: number;
	publicRepos: number;
	privateRepos: number;
	mirrors: number;
	openIssues: number;
	openPRs: number;
}

/** How many of the sources a sum asked are in it. */
export interface Coverage {
	read: number;
	of: number;
}

/** What the GameOps card reads of the fleet summary. */
export interface GameOpsReading {
	up: number;
	games: number;
	players: number | null;
	/** Of the games that report players at all. */
	playersRead: Coverage;
	restarts: number | null;
	/** Of the pods running now. */
	restartsRead: Coverage;
	troubled: { name: string; state: string; down: string[] }[];
}

export interface CardData {
	grafana: Monitor;
	argo: Deployments;
	gameops: GameOpsReading;
	vm: VmSummary;
	forgejo: ForgejoSummary;
	edge: EdgeSummary;
	clickhouse: ClickHouseSummary;
	telemetry: TelemetrySummary;
	security: SecuritySummary;
	kanban: KanbanSummary;
	report: ReportSummary;
	releases: ReleasesSummary;
	deps: DepsSummary;
	graph: GraphSummary;
}

export type CardId = keyof CardData;

/** What a slot's tone means; tone only ever carries state. warn/crit: a count of trouble, muted at zero. health: ok only when the
 *  whole set is fine. pct: by load threshold. info: secondary text. */
export type SlotKind = 'plain' | 'info' | 'warn' | 'crit' | 'health' | 'pct';

/** The kanban groups a plain slot can stand for; each app gives them a colour. */
export type Group = 'done' | 'active' | 'theory' | 'backlog';

export interface Slot {
	label: string;
	kind: SlotKind;
	/** Holds words, or a count its source may not have, so it never starts at 0. */
	text?: boolean;
	group?: Group;
}

export type Tone = 'info' | 'muted' | 'ok' | 'warn' | 'bad';

const slot = (kind: SlotKind) => (label: string): Slot => ({ label, kind });
const plain = slot('plain');
const info = slot('info');
const warn = slot('warn');
const crit = slot('crit');
const health = slot('health');
const pct = slot('pct');
const grouped = (label: string, group: Group): Slot => ({ label, kind: 'plain', group });
const words = (kind: SlotKind) => (label: string): Slot => ({ label, kind, text: true });
const infoWords = words('info');
const plainWords = words('plain');

export interface CardFace {
	title: string;
	/** Every metric the card can show, in order. Pending, settled and
	 *  unreachable bodies all draw these, so data arriving only changes values. */
	slots: readonly Slot[];
}

export const CARD_FACES: Record<CardId, CardFace> = {
	grafana: {
		title: 'Cluster Monitoring',
		slots: [
			plain('Nodes'),
			pct('CPU'),
			pct('Memory'),
			plain('Pods'),
			plain('Namespaces'),
			plainWords('WireGuard peers'),
		],
	},
	argo: {
		title: 'Deployments',
		slots: [
			plain('Apps'),
			health('Healthy'),
			health('Synced'),
			warn('Out of sync'),
			crit('Degraded'),
		],
	},
	gameops: {
		title: 'GameOps',
		slots: [plain('Games up'), plain('Games'), infoWords('Players'), warn('Restarts')],
	},
	vm: {
		title: 'Virtual Machines',
		slots: [plain('Running'), warn('Stopped'), plain('Total')],
	},
	forgejo: {
		title: 'Forgejo',
		slots: [
			plain('Repos'),
			plain('Private'),
			plain('Mirrors'),
			warn('Issues'),
			plain('PRs'),
		],
	},
	edge: {
		title: 'Edge Functions',
		slots: [plain('Functions'), health('Operational'), plain('Sweep time')],
	},
	clickhouse: {
		title: 'Log Aggregation',
		slots: [plain('Logs/hr'), crit('Errors'), warn('Warns'), plain('Namespaces')],
	},
	telemetry: {
		title: 'Frontend health',
		slots: [crit('Issues'), plain('Events'), plainWords('LCP p75'), plainWords('INP p75')],
	},
	security: {
		title: 'Security Audit',
		slots: [crit('Critical'), warn('High'), plain('Medium'), plain('Total')],
	},
	kanban: {
		title: 'Project Board',
		slots: [
			plain('Total Items'),
			grouped('Done', 'done'),
			grouped('Active', 'active'),
			grouped('Theory', 'theory'),
			grouped('Backlog', 'backlog'),
			crit('Error'),
			info('No status'),
		],
	},
	report: {
		title: 'Workspace Report',
		slots: [
			plain('Files'),
			plain('Code lines'),
			infoWords('Node'),
			infoWords('moon'),
			infoWords('pnpm'),
		],
	},
	releases: {
		title: 'Release Radar',
		slots: [
			plain('Projects'),
			warn('Waiting'),
			plain('Tag pending'),
			plain('Unreleased changes'),
		],
	},
	deps: {
		title: 'Outdated Dependencies',
		slots: [plain('Outdated'), warn('Major'), plain('npm'), plain('cargo')],
	},
	graph: {
		title: 'Dependency Graph',
		slots: [plain('Projects'), plain('Apps'), plain('Libs'), plain('Tools')],
	},
};

export interface Metric {
	label: string;
	value: string | number;
	unit?: string;
	tone?: Tone;
	group?: Group;
}

/** The row under the metrics. */
export type CardExtra =
	| { kind: 'notes'; items: { text: string; count?: string; tone?: Tone }[] }
	| { kind: 'shares'; parts: { name: string; count: number }[] }
	| { kind: 'nodes'; items: NodeLoads[] };

export interface CardView {
	metrics: Metric[];
	/** What a sum leaves out, one phrase a figure; absent when all was read. */
	partial?: string[];
	extra?: CardExtra;
}

const DASH = '—';

/** One settled value; `ok` feeds a health slot, `label` overrides the slot's. */
export interface Reading {
	value: string | number;
	unit?: string;
	label?: string;
	ok?: boolean;
}

export interface Settled {
	readings: Reading[];
	partial?: string[];
	extra?: CardExtra;
}

/** The tone a slot has before any data. */
function restTone(s: Slot): Tone | undefined {
	switch (s.kind) {
		case 'info':
			return 'info';
		case 'warn':
		case 'crit':
			return 'muted';
		default:
			return undefined;
	}
}

function slotTone(s: Slot, r: Reading): Tone | undefined {
	if (r.value === DASH) return restTone(s);
	const n = typeof r.value === 'number' ? r.value : parseFloat(r.value);
	switch (s.kind) {
		case 'warn':
			return n > 0 ? 'warn' : 'muted';
		case 'crit':
			return n > 0 ? 'bad' : 'muted';
		case 'health':
			return r.ok ? 'ok' : 'warn';
		case 'pct':
			return Number.isNaN(n) ? undefined : loadTone(n);
		default:
			return restTone(s);
	}
}

const resting = (s: Slot, value: string | number): Metric => ({
	label: s.label,
	value,
	tone: restTone(s),
	group: s.group,
});

/** Unreachable: a dash in every slot, since a zero would claim a count. */
const dashed = (slots: readonly Slot[]) => slots.map((s) => resting(s, DASH));

/** Still loading: counts stand at zero in their final places and climb when
 *  the data lands; slots holding words wait under a dash. */
const pending = (slots: readonly Slot[]) =>
	slots.map((s) => resting(s, s.text ? DASH : 0));

// Columns that are neither shipped nor in flight: ideas, parked work and
// failures. Counting them as "active" made a 357-item board read as 129 busy.
const NOT_IN_FLIGHT = new Set(['Done', 'Theory', 'Backlog', 'Error']);

/** Null where the feed left out the column, or one the figure needs. */
export interface KanbanBreakdown {
	done: number | null;
	active: number | null;
	theory: number | null;
	backlog: number | null;
	error: number | null;
	// The project total counts items the per-column summary never saw (no
	// status set), so the columns alone do not add up to it.
	unsorted: number | null;
}

export function kanbanBreakdown(
	columns: Record<string, number>,
	totalItems: number | null,
): KanbanBreakdown {
	let active: number | null = null;
	let sum = 0;
	for (const [name, n] of Object.entries(columns)) {
		sum += n;
		if (!NOT_IN_FLIGHT.has(name)) active = (active ?? 0) + n;
	}
	const whole = [...NOT_IN_FLIGHT].every((name) => name in columns);
	return {
		done: columns['Done'] ?? null,
		active,
		theory: columns['Theory'] ?? null,
		backlog: columns['Backlog'] ?? null,
		error: columns['Error'] ?? null,
		unsorted:
			whole && totalItems !== null ? Math.max(0, totalItems - sum) : null,
	};
}

const badNotes = (texts: string[]): CardExtra => ({
	kind: 'notes',
	items: texts.map((text) => ({ text, tone: 'bad' })),
});

/** A count its source may not have given. */
const known = (value: number | null): Reading => ({ value: value ?? DASH });

/** Says how much was read where that is some but not all; a dash says none. */
const partly = (...sums: [name: string, c: Coverage, what: string][]) =>
	sums
		.filter(([, { read, of }]) => read > 0 && read < of)
		.map(([name, { read, of }, what]) => `${name} read: ${read} of ${of} ${what}`);

const nodesExtra = (hosts: NodeLoads[]): CardExtra => ({
	kind: 'nodes',
	items: hosts.length ? hosts : [NO_NODE],
});

/** What a card shows once its data is in, slot by slot. */
export function settled<K extends CardId>(id: K, data: CardData[K]): Settled {
	return read(id, data);
}

function read(id: CardId, data: unknown): Settled {
	switch (id) {
		case 'grafana': {
			const g = data as Monitor;
			const nodes = g.nodes ?? 0;
			const load = (name: string, v: number | null, read: number): Reading =>
				v == null
					? { value: DASH }
					: {
							value: v,
							unit: '%',
							label:
								read < nodes ? `${name} (${read} of ${nodes} nodes)` : undefined,
						};
			return {
				readings: [
					{ value: g.nodes ?? DASH },
					load('CPU', g.cpuPercent, g.cpuNodes),
					load('Memory', g.memoryPercent, g.memoryNodes),
					{ value: g.pods ?? DASH },
					{ value: g.namespaces ?? DASH },
					{ value: g.peers ?? DASH },
				],
				extra: nodesExtra(g.hosts),
			};
		}
		case 'argo': {
			const a = data as Deployments;
			const names = degradedNames(a);
			const { health, sync } = appsRead(a);
			const all = (n: number, read: number): Reading =>
				read ? { value: n, ok: n === a.total } : { value: DASH };
			return {
				readings: [
					known(a.total || null),
					all(a.healthy, health),
					all(a.synced, sync),
					known(sync ? a.out_of_sync : null),
					known(health ? a.degraded : null),
				],
				partial: partly(
					['Health', { read: health, of: a.total }, 'apps'],
					['Sync', { read: sync, of: a.total }, 'apps'],
				),
				extra: names.length
					? badNotes([
							`Degraded: ${names.slice(0, 5).join(', ')}${names.length > 5 ? ', …' : ''}`,
						])
					: undefined,
			};
		}
		case 'gameops': {
			const g = data as GameOpsReading;
			return {
				readings: [
					{ value: g.up, ok: g.up === g.games },
					{ value: g.games },
					{ value: g.players === null ? DASH : String(g.players) },
					known(g.restarts),
				],
				partial: partly(
					['Players', g.playersRead, 'games'],
					['Restarts', g.restartsRead, 'pods'],
				),
				extra: badNotes(
					g.troubled.map((t) =>
						t.state === 'down'
							? `${t.name} down`
							: `${t.name}: ${t.down.join(', ')} down`,
					),
				),
			};
		}
		case 'vm': {
			const v = data as VmSummary;
			return {
				readings: [{ value: v.running }, { value: v.stopped }, { value: v.total }],
			};
		}
		case 'forgejo': {
			const f = data as ForgejoSummary;
			// The other counts are summed over one page of repos; say so when
			// that page is not the whole set.
			const partial = f.sampledRepos < f.totalRepos || !f.totalExact;
			const scope = partial ? ` (newest ${f.sampledRepos})` : '';
			return {
				readings: [
					{ value: f.totalExact ? f.totalRepos : `${f.totalRepos}+` },
					{ value: f.privateRepos, label: `Private${scope}` },
					{ value: f.mirrors, label: `Mirrors${scope}` },
					{ value: f.openIssues, label: `Issues${scope}` },
					{ value: f.openPRs, label: `PRs${scope}` },
				],
			};
		}
		case 'edge': {
			const e = data as EdgeSummary;
			const failed = e.failed ?? [];
			return {
				readings: [
					{ value: e.total },
					{ value: e.operational, ok: e.operational === e.total },
					{ value: e.sweepMs, unit: 'ms' },
				],
				extra: failed.length
					? badNotes([
							`Failing: ${failed.join(', ')}${e.total - e.operational > failed.length ? ', …' : ''}`,
						])
					: undefined,
			};
		}
		case 'clickhouse': {
			const c = data as ClickHouseSummary;
			return {
				readings: [
					{ value: c.totalLogs.toLocaleString() },
					{ value: c.errors },
					{ value: c.warns },
					{ value: c.namespaces },
				],
			};
		}
		case 'telemetry': {
			const t = data as TelemetrySummary;
			const ms = (v: number | null) =>
				v == null ? DASH : v >= 1000 ? `${(v / 1000).toFixed(2)} s` : `${Math.round(v)} ms`;
			const least = (n: number) => `${n.toLocaleString()}${t.capped ? '+' : ''}`;
			return {
				readings: [
					{ value: t.capped ? least(t.issues) : t.issues },
					{ value: least(t.events) },
					{ value: ms(t.lcp) },
					{ value: ms(t.inp) },
				],
			};
		}
		case 'security': {
			const s = data as SecuritySummary;
			return {
				readings: [
					known(s.critical),
					known(s.high),
					known(s.medium),
					known(s.total),
				],
			};
		}
		case 'kanban': {
			const k = data as KanbanSummary;
			const b = kanbanBreakdown(k.columns, k.total_items);
			return {
				readings: [
					known(k.total_items),
					known(b.done),
					known(b.active),
					known(b.theory),
					known(b.backlog),
					known(b.error),
					known(b.unsorted),
				],
				extra: {
					kind: 'shares',
					parts: Object.entries(k.columns)
						.filter(([, count]) => count > 0)
						.map(([name, count]) => ({ name, count })),
				},
			};
		}
		case 'report': {
			const r = data as ReportSummary;
			return {
				readings: [
					{ value: r.totalFiles.toLocaleString() },
					{ value: r.totalLines.toLocaleString() },
					{ value: r.node },
					{ value: r.moon },
					{ value: r.pnpm },
				],
				extra: {
					kind: 'notes',
					items: r.topLanguages.map((l) => ({
						text: l.name,
						count: l.lines.toLocaleString(),
					})),
				},
			};
		}
		case 'releases': {
			const r = data as ReleasesSummary;
			return {
				readings: [
					known(r.total),
					known(r.waiting),
					known(r.tagPending),
					known(r.unreleased),
				],
			};
		}
		case 'deps': {
			const d = data as DepsSummary;
			return {
				readings: [
					{ value: d.total },
					known(d.major),
					known(d.node),
					known(d.rust),
				],
			};
		}
		case 'graph': {
			const g = data as GraphSummary;
			return {
				readings: [
					{ value: g.totalProjects },
					{ value: g.apps },
					{ value: g.libs },
					{ value: g.tools },
				],
			};
		}
	}
}

/** Values for a card's slots. Loading with nothing yet shows the pending
 *  zeros; a refresh keeps the last values rather than flashing back to them;
 *  no data once settled is a dash, as the status chip says why. */
export function cardView<K extends CardId>(
	id: K,
	status: ServiceStatus,
	data: CardData[K] | null | undefined,
): CardView {
	const { slots } = CARD_FACES[id];
	if (data == null)
		return {
			metrics: status === 'loading' ? pending(slots) : dashed(slots),
			extra: id === 'grafana' ? nodesExtra([]) : undefined,
		};
	const { readings, partial, extra } = settled(id, data);
	return {
		metrics: slots.map((s, i) => {
			const r = readings[i] ?? { value: DASH };
			return {
				label: r.label ?? s.label,
				value: r.value,
				unit: r.unit,
				tone: slotTone(s, r),
				group: s.group,
			};
		}),
		...(partial?.length ? { partial } : {}),
		extra,
	};
}
