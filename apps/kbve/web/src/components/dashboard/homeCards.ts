import { iconMarkup, type IconName } from '../icons/Icon';
import { countTo, setFigure } from './countUp';
import { getThresholdColor, statusLabel, type ServiceStatus } from './homeStatus';
import {
	CARD_FACES,
	cardView as viewOf,
	type CardData,
	type CardExtra,
	type CardFace,
	type CardId,
	type Group,
	type Metric as SharedMetric,
	type SlotKind,
	type Tone,
} from '@kbve/dash';
import { esc } from './html';

export type { CardId } from '@kbve/dash';

// The card frames are written at build time by AstroDashboardHome from this
// table; the browser only fills `[data-svc-metrics]` and the status chrome. One
// table keeps the HTML and the painter from drifting apart.

interface CardFrame {
	id: CardId;
	description: string;
	href: string;
	icon: IconName;
	accent: string;
	/** Rendered `hidden`; the island reveals it for a staff session. */
	staff?: boolean;
	span?: 2 | 3;
	/** The body carries a row under the metrics (bar, chips, languages). */
	tall?: boolean;
}

export type CardDef = CardFrame & CardFace;

const FRAMES: readonly CardFrame[] = [
	{
		id: 'grafana',
		description: 'Prometheus metrics & node health',
		href: '/dashboard/grafana/',
		icon: 'chart',
		accent: '#06b6d4',
		staff: true,
	},
	{
		id: 'argo',
		description: 'ArgoCD application sync & health',
		href: '/dashboard/argo/',
		icon: 'gitBranch',
		accent: '#8b5cf6',
		staff: true,
	},
	{
		id: 'gameops',
		description: 'Every game server, and its console',
		href: '/dashboard/gameops/',
		icon: 'gamepad',
		accent: '#f97316',
		staff: true,
		tall: true,
	},
	{
		id: 'vm',
		description: 'KubeVirt build & dev VMs',
		href: '/dashboard/vm/',
		icon: 'server',
		accent: '#6366f1',
		staff: true,
	},
	{
		id: 'forgejo',
		description: 'Self-hosted Git repositories',
		href: '/dashboard/forgejo/',
		icon: 'gitFork',
		accent: '#e85d04',
		staff: true,
	},
	{
		id: 'edge',
		description: 'Supabase serverless health',
		href: '/dashboard/edge/',
		icon: 'zap',
		accent: '#22c55e',
		staff: true,
	},
	{
		id: 'clickhouse',
		description: 'ClickHouse cluster log analytics',
		href: '/dashboard/clickhouse/',
		icon: 'database',
		accent: '#f59e0b',
		staff: true,
	},
	{
		id: 'telemetry',
		description: 'Browser errors & page speed, last 24h',
		href: '/dashboard/telemetry/',
		icon: 'activity',
		accent: '#ec4899',
		staff: true,
	},
	{
		id: 'security',
		description: 'Weekly scan of npm and cargo advisories',
		href: '/dashboard/security/',
		icon: 'shield',
		accent: '#ef4444',
	},
	{
		id: 'kanban',
		description: 'Work items by pipeline stage',
		href: '/dashboard/kanban/',
		icon: 'kanban',
		accent: '#3b82f6',
		span: 3,
		tall: true,
	},
	{
		id: 'report',
		description: 'moon monorepo environment & LOC stats',
		href: '/dashboard/security/#workspace',
		icon: 'report',
		accent: '#a855f7',
		span: 2,
		tall: true,
	},
	{
		id: 'releases',
		description: 'Version manifests against git tags',
		href: '/dashboard/releases/',
		icon: 'tag',
		accent: '#10b981',
	},
	{
		id: 'deps',
		description: 'npm and cargo packages behind latest',
		href: '/dashboard/security/#dependencies',
		icon: 'layers',
		accent: '#ec4899',
	},
	{
		id: 'graph',
		description: 'moon project dependency map',
		href: '/graph/',
		icon: 'graph',
		accent: '#14b8a6',
	},
];

export const CARDS: readonly CardDef[] = FRAMES.map((f) => ({
	...f,
	...CARD_FACES[f.id],
}));

export const BANNER_SERVICES: readonly {
	id: CardId;
	name: string;
	staff?: boolean;
}[] = [
	{ id: 'grafana', name: 'Monitoring', staff: true },
	{ id: 'argo', name: 'Deployments', staff: true },
	{ id: 'gameops', name: 'GameOps', staff: true },
	{ id: 'clickhouse', name: 'Logs', staff: true },
	{ id: 'vm', name: 'VMs', staff: true },
	{ id: 'forgejo', name: 'Forgejo', staff: true },
	{ id: 'edge', name: 'Edge', staff: true },
	{ id: 'security', name: 'Security' },
];

/** Every verdict the banner can show; the page reserves the widest. */
export const OVERALL_LABELS = [
	'Checking services...',
	'All Systems Operational',
	'Service Disruption Detected',
	'Partial Degradation',
] as const;

export function overallStatus(flags: {
	anyLoading: boolean;
	allOk: boolean;
	anyError: boolean;
}): { color: string; label: string } {
	if (flags.anyLoading)
		return { color: 'var(--kbve-status-neutral)', label: 'Checking services...' };
	if (flags.allOk)
		return { color: 'var(--kbve-status-healthy)', label: 'All Systems Operational' };
	if (flags.anyError)
		return { color: 'var(--kbve-status-critical)', label: 'Service Disruption Detected' };
	return { color: 'var(--kbve-status-warning)', label: 'Partial Degradation' };
}

export const STATUS_ICON: Record<ServiceStatus, IconName> = {
	loading: 'loader',
	ok: 'check',
	error: 'error',
	unavailable: 'warn',
	degraded: 'warn',
	stale: 'warn',
};

export function icon(name: IconName, size: number, className?: string): string {
	const svg = iconMarkup(name, { size });
	return className ? svg.replace('<svg ', `<svg class="${className}" `) : svg;
}

export function statusChipHtml(status: ServiceStatus, age?: string | null): string {
	const when = age ? `<span class="svc-card__age">${esc(age)}</span>` : '';
	return `<span class="svc-pill">${icon(STATUS_ICON[status], 12, status === 'loading' ? 'svc-spin' : undefined)}${statusLabel(status)}</span>${when}`;
}

export interface Metric {
	label: string;
	value: string | number;
	unit?: string;
	color?: string;
}

function metricHtml({ label, value, unit, color }: Metric): string {
	const style = color
		? ` style="--svc-metric: ${esc(color)}"`
		: '';
	return `<div class="svc-metric" data-slot><div class="svc-metric__value"${style}><span data-v>${esc(value)}</span><span class="svc-metric__unit" data-u${unit ? '' : ' hidden'}>${esc(unit ?? '')}</span></div><div class="svc-metric__label" data-l>${esc(label)}</div></div>`;
}

const COLUMN_COLORS: Record<string, string> = {
	Theory: 'var(--dash-cat-violet)',
	AI: 'var(--dash-cat-cyan)',
	Todo: 'var(--dash-cat-blue)',
	Backlog: 'var(--dash-cat-indigo)',
	Error: 'var(--kbve-status-critical)',
	Support: 'var(--kbve-status-warning)',
	Staging: 'var(--dash-cat-orange)',
	Review: 'var(--dash-cat-yellow)',
	Done: 'var(--kbve-status-healthy)',
};

function columnBarHtml(parts: readonly { name: string; count: number }[]): string {
	const total = parts.reduce((s, p) => s + p.count, 0);
	if (total === 0) return '';
	const segments = parts
		.map(({ name: col, count }) => {
			const color = COLUMN_COLORS[col] ?? 'var(--dash-cat-gray)';
			return `<div title="${esc(col)}: ${count}" style="width: ${(count / total) * 100}%; background: ${color}; min-width: 2px"></div>`;
		})
		.join('');
	const legend = parts
		.map(({ name: col, count }) => {
			const color = COLUMN_COLORS[col] ?? 'var(--dash-cat-gray)';
			return `<span class="svc-legend__item"><span class="svc-legend__swatch" style="--svc-swatch: ${color}"></span>${esc(col)} ${count}</span>`;
		})
		.join('');
	return `<div class="svc-stack"><div><div class="svc-bar">${segments}</div><div class="svc-legend">${legend}</div></div></div>`;
}

export interface CardView {
	metrics: Metric[];
	/** Markup for the row under the metrics (bar, chips); empty hides it. */
	extra: string;
}

const bodyHtml = ({ metrics, extra }: CardView) =>
	`<div class="svc-stack"><div class="svc-stack__row">${metrics.map(metricHtml).join('')}</div><div class="svc-extra" data-svc-extra${extra ? '' : ' hidden'}>${extra}</div></div>`;

const GROUP_COLOR: Record<Group, string> = {
	done: 'var(--kbve-status-healthy)',
	active: 'var(--dash-cat-blue)',
	theory: 'var(--dash-cat-violet)',
	backlog: 'var(--dash-cat-indigo)',
};

const TONE_COLOR: Record<Tone, string> = {
	info: 'var(--sl-color-gray-3)',
	muted: 'var(--dash-cat-gray)',
	ok: 'var(--kbve-status-healthy)',
	warn: 'var(--kbve-status-warning)',
	bad: 'var(--kbve-status-critical)',
};

function metricColor(kind: SlotKind, m: SharedMetric): string | undefined {
	if (m.group) return GROUP_COLOR[m.group];
	if (kind === 'pct' && typeof m.value === 'number' && m.tone)
		return getThresholdColor(m.value);
	return m.tone && TONE_COLOR[m.tone];
}

/** Written once at build time; every later state patches into these nodes. */
export function pendingBodyHtml(card: CardDef): string {
	return cardBodyHtml(card, 'loading', null);
}

// Names are the point of a degraded card, so they are listed rather than
// counted; the tooltip carries the exact latency for the ones that are fine.
function chipsHtml(items: Extract<CardExtra, { kind: 'notes' }>['items']): string {
	if (items.length === 0) return '';
	return `<div class="svc-langs">${items
		.map(
			(i) =>
				`<span class="svc-lang"${i.tone ? ` style="color: ${esc(TONE_COLOR[i.tone])}"` : ''}>${esc(i.text)}${i.count ? ` <span class="svc-lang__count">${esc(i.count)}</span>` : ''}</span>`,
		)
		.join('')}</div>`;
}

function nodesHtml(items: Extract<CardExtra, { kind: 'nodes' }>['items']): string {
	return `<div class="svc-nodes">${items
		.map(
			(n) =>
				`<div><div class="svc-node__head"><span class="svc-node__name">${esc(n.name)}</span> <span class="svc-node__os">${esc(n.os)}</span></div><div class="svc-node__loads">${n.loads
					.map(
						(l) =>
							`<div class="svc-load"><div class="svc-load__head"><span>${esc(l.label)}</span><span class="svc-load__text">${esc(l.text)}</span></div><div class="svc-load__bar" aria-hidden="true"><div style="width: ${l.percent ?? 0}%; background: ${getThresholdColor(l.percent ?? 0)}"></div></div></div>`,
					)
					.join('')}</div></div>`,
		)
		.join('')}</div>`;
}

function extraHtml(extra: CardExtra | undefined, partial: string[] = []): string {
	if (partial.length)
		return chipsHtml([
			...partial.map((text) => ({ text })),
			...(extra?.kind === 'notes' ? extra.items : []),
		]);
	if (!extra) return '';
	switch (extra.kind) {
		case 'shares':
			return columnBarHtml(extra.parts);
		case 'nodes':
			return nodesHtml(extra.items);
		case 'notes':
			return chipsHtml(extra.items);
	}
}

/** `@kbve/dash`'s view of a card in this site's colours and markup. */
export function cardView(
	card: CardDef,
	status: ServiceStatus,
	data: unknown,
): CardView {
	const v = viewOf(card.id, status, data as CardData[CardId] | null);
	return {
		metrics: v.metrics.map((m, i) => ({
			label: m.label,
			value: m.value,
			unit: m.unit,
			color: metricColor(card.slots[i].kind, m),
		})),
		extra: extraHtml(v.extra, v.partial),
	};
}

/** Full markup for a state; the page only ever writes the pending one, and the
 *  binder patches values into it. */
export function cardBodyHtml(
	card: CardDef,
	status: ServiceStatus,
	data: unknown,
): string {
	return bodyHtml(cardView(card, status, data));
}

const written = new WeakMap<Element, string>();

/** Writes a view into the nodes `pendingBodyHtml` laid down: text and colour
 *  only, so a refresh re-parses nothing. */
export function patchBody(root: Element, v: CardView): void {
	const slots = root.querySelectorAll<HTMLElement>('[data-slot]');
	v.metrics.forEach((m, i) => {
		const slot = slots[i];
		if (!slot) return;
		const value = slot.querySelector<HTMLElement>('[data-v]')!;
		const unit = slot.querySelector<HTMLElement>('[data-u]')!;
		const label = slot.querySelector<HTMLElement>('[data-l]')!;
		const text = String(m.value);
		const figure = typeof m.value === 'number' ? text : /^-?[\d,]+(\.\d+)?$/.test(text) ? text : null;
		if (figure !== null) {
			const n = Number(figure.replace(/,/g, ''));
			countTo(value, n, (figure.split('.')[1] ?? '').length);
		} else setFigure(value, text);
		if (unit.textContent !== (m.unit ?? '')) unit.textContent = m.unit ?? '';
		unit.hidden = !m.unit;
		if (label.textContent !== m.label) label.textContent = m.label;
		const box = value.parentElement!;
		if (m.color) box.style.setProperty('--svc-metric', m.color);
		else box.style.removeProperty('--svc-metric');
	});
	const extra = root.querySelector<HTMLElement>('[data-svc-extra]');
	if (extra && (written.get(extra) ?? '') !== v.extra) {
		written.set(extra, v.extra);
		extra.innerHTML = v.extra;
		extra.hidden = !v.extra;
	}
}
