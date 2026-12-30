// Hover rides on data-tip for @kbve/astro's tooltip; click data on data-kb-* for kanbanChartTooltip's
// binder.
import { arc, pie } from 'd3-shape';
import { treemap, hierarchy, treemapSquarify } from 'd3-hierarchy';
import { scaleTime, scaleLinear } from 'd3-scale';
import { extent } from 'd3-array';
import { timeFormat } from 'd3-time-format';
import { sankey, sankeyLinkHorizontal, sankeyLeft } from 'd3-sankey';
import {
	COLUMN_COLORS,
	COLUMN_ORDER,
	type KanbanData,
	type KanbanItem,
} from './kanbanData';
import { esc } from './html';

const n2 = (n: number) => String(Math.round(n * 100) / 100);

const tip = (label: string, value: string) =>
	`data-tip="${esc(label)}" data-tip-sub="${esc(value)}"`;

const listCol = (col: string, count: number, color: string) =>
	`data-kb-list-col="${esc(col)}" data-kb-subtitle="${esc(`${count} items in this column`)}" data-kb-accent="${esc(color)}"`;

const activeColumns = (summary: Record<string, number>) =>
	COLUMN_ORDER.filter((k) => (summary[k] ?? 0) > 0);

export function donutSvg(data: KanbanData): string {
	const entries = activeColumns(data.summary).map((k) => ({
		name: k,
		value: data.summary[k],
		color: COLUMN_COLORS[k],
	}));
	const size = 420;
	const radius = size / 2;
	const arcGen = arc<any>()
		.innerRadius(radius * 0.55)
		.outerRadius(radius - 4);
	const arcs = pie<(typeof entries)[0]>()
		.value((d) => d.value)
		.sort(null)(entries);
	const total = entries.reduce((s, e) => s + e.value, 0);

	const paths = arcs
		.map((d) => {
			const pct =
				total > 0 ? ((d.data.value / total) * 100).toFixed(1) : '0';
			return `<path d="${arcGen(d) ?? ''}" fill="${d.data.color}" stroke="var(--sl-color-bg-nav, #111)" stroke-width="2" ${tip(d.data.name, `${d.data.value} items (${pct}%) — click to view`)} ${listCol(d.data.name, d.data.value, d.data.color)}></path>`;
		})
		.join('');

	return `<svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}"><g transform="translate(${radius},${radius})">${paths}<text text-anchor="middle" y="-6" fill="var(--sl-color-text, #e6edf3)" font-size="36" font-weight="700">${total}</text><text text-anchor="middle" y="16" fill="var(--sl-color-gray-3, #8b949e)" font-size="11" font-weight="500">TOTAL ITEMS</text></g></svg>`;
}

export function treemapSvg(data: KanbanData): string {
	const width = 800;
	const height = 450;
	const children = activeColumns(data.summary).map((k) => ({
		name: k,
		value: data.summary[k],
		color: COLUMN_COLORS[k],
	}));
	const root = hierarchy<any>({ children }).sum((d: any) => d.value ?? 0);
	treemap<any>().size([width, height]).padding(3).tile(treemapSquarify)(root);

	const cells = root
		.leaves()
		.map((leaf: any) => {
			const w = leaf.x1 - leaf.x0;
			const h = leaf.y1 - leaf.y0;
			let out = `<g ${tip(leaf.data.name, `${leaf.data.value} items — click to view`)} ${listCol(leaf.data.name, leaf.data.value, leaf.data.color)}><rect x="${n2(leaf.x0)}" y="${n2(leaf.y0)}" width="${n2(w)}" height="${n2(h)}" rx="6" fill="${leaf.data.color}" opacity="0.85"></rect>`;
			if (w > 40 && h > 30) {
				out += `<text x="${n2(leaf.x0 + 8)}" y="${n2(leaf.y0 + 18)}" fill="#fff" font-size="${w > 80 ? 12 : 10}" font-weight="600" pointer-events="none">${esc(leaf.data.name)}</text>`;
			}
			if (w > 30 && h > 45) {
				out += `<text x="${n2(leaf.x0 + 8)}" y="${n2(leaf.y0 + 34)}" fill="rgba(255,255,255,0.7)" font-size="${w > 80 ? 11 : 9}" font-weight="400" pointer-events="none">${leaf.data.value} items</text>`;
			}
			return `${out}</g>`;
		})
		.join('');

	return `<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" class="kb-svg-round">${cells}</svg>`;
}

// Hashed, not Math.random(): a build has to put the dots in the same place
// every time or every deploy shows a different chart.
function jitterFor(item: KanbanItem): number {
	const h = Math.imul(item.number, 2654435761) >>> 0;
	return ((h % 1000) / 1000 - 0.5) * 12;
}

export function timelineSvg(data: KanbanData): string {
	const width = 900;
	const height = 400;
	const shell = (inner: string) =>
		`<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">${inner}</svg>`;

	// Done is left out: it is most of the board and would bury the rest.
	const items: (KanbanItem & { column: string })[] = [];
	for (const col of COLUMN_ORDER) {
		if (col === 'Done') continue;
		for (const item of data.columns[col] ?? []) {
			if (item.date) items.push({ ...item, column: col });
		}
	}
	if (items.length === 0) return shell('');

	const margin = { top: 20, right: 20, bottom: 40, left: 20 };
	const innerW = width - margin.left - margin.right;
	const innerH = height - margin.top - margin.bottom;
	const [minDate, maxDate] = extent(
		items.map((d) => new Date(d.date)),
	) as [Date, Date];
	const xScale = scaleTime().domain([minDate, maxDate]).range([0, innerW]);
	const colIndex = new Map(
		COLUMN_ORDER.filter((c) => c !== 'Done').map((c, i) => [c, i]),
	);
	const yScale = scaleLinear()
		.domain([0, colIndex.size - 1])
		.range([0, innerH]);

	const fmt = timeFormat('%b %Y');
	let out = '';
	for (const t of xScale.ticks(6)) {
		const x = n2(xScale(t));
		out += `<line x1="${x}" x2="${x}" y1="0" y2="${innerH}" stroke="var(--sl-color-gray-5, #262626)" stroke-width="1"></line><text x="${x}" y="${innerH + 20}" text-anchor="middle" fill="var(--sl-color-gray-4, #6b7280)" font-size="9">${esc(fmt(t))}</text>`;
	}
	for (const [col, idx] of colIndex) {
		out += `<text x="${innerW + 4}" y="${n2(yScale(idx) + 3)}" fill="${COLUMN_COLORS[col]}" font-size="8" font-weight="600">${esc(col)}</text>`;
	}
	for (const item of items) {
		const x = n2(xScale(new Date(item.date)));
		const y = n2(yScale(colIndex.get(item.column) ?? 0) + jitterFor(item));
		out += `<circle cx="${x}" cy="${y}" r="4" fill="${COLUMN_COLORS[item.column] ?? '#6b7280'}" opacity="0.8" ${tip(`#${item.number} ${item.title}`, `${item.column} · ${item.date}`)} data-kb-item="${item.number}" data-kb-col="${esc(item.column)}"></circle>`;
	}
	return shell(`<g transform="translate(${margin.left},${margin.top})">${out}</g>`);
}

const PHASE_OF: Record<string, string> = {
	Theory: 'phase:Planning',
	AI: 'phase:Planning',
	Backlog: 'phase:Planning',
	Todo: 'phase:Active',
	Staging: 'phase:Active',
	Review: 'phase:Active',
	Error: 'phase:Blocked',
	Support: 'phase:Blocked',
	Done: 'phase:Done',
};
const PHASE_NAME: Record<string, string> = {
	'phase:Planning': 'Planning',
	'phase:Active': 'Active',
	'phase:Blocked': 'Blocked',
	'phase:Done': 'Done',
};
const PHASE_FILL: Record<string, string> = {
	'phase:Planning': '#8b5cf6',
	'phase:Active': '#3b82f6',
	'phase:Blocked': '#ef4444',
	'phase:Done': '#22c55e',
};

export function sankeySvg(data: KanbanData): string {
	const width = 900;
	const height = 420;
	const shell = (inner: string) =>
		`<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">${inner}</svg>`;

	const columns = activeColumns(data.summary);
	// Phase ids are prefixed so "Done" the column and "Done" the phase are two nodes.
	const phases = Object.keys(PHASE_NAME).filter((p) =>
		columns.some((c) => PHASE_OF[c] === p),
	);
	const nodeList = [...columns, ...phases];
	const nodeIndex = new Map(nodeList.map((n, i) => [n, i]));
	const links = columns.map((col) => ({
		source: nodeIndex.get(col)!,
		target: nodeIndex.get(PHASE_OF[col])!,
		value: data.summary[col] ?? 0,
	}));
	if (links.length === 0) return shell('');

	const graph = sankey<any, any>()
		.nodeId((d: any) => d.index)
		.nodeAlign(sankeyLeft)
		.nodeWidth(16)
		.nodePadding(14)
		.extent([
			[16, 16],
			[width - 16, height - 16],
		])({
		nodes: nodeList.map((name, i) => ({ name, index: i })),
		links: links.map((l) => ({ ...l })),
	});

	const pathGen = sankeyLinkHorizontal();
	let linkOut = '';
	for (const link of graph.links as any[]) {
		const src = PHASE_NAME[link.source.name] ?? link.source.name;
		const tgt = PHASE_NAME[link.target.name] ?? link.target.name;
		linkOut += `<path d="${pathGen(link) ?? ''}" stroke="${COLUMN_COLORS[link.source.name] ?? '#6b7280'}" stroke-width="${n2(Math.max(link.width ?? 1, 1))}" stroke-opacity="0.35" ${tip(`${src} → ${tgt}`, `${link.value} items`)}></path>`;
	}

	let nodeOut = '';
	for (const node of graph.nodes as any[]) {
		const isPhase = phases.includes(node.name);
		const name = isPhase ? (PHASE_NAME[node.name] ?? node.name) : node.name;
		const color = isPhase
			? (PHASE_FILL[node.name] ?? '#6b7280')
			: (COLUMN_COLORS[node.name] ?? '#6b7280');
		nodeOut += `<rect x="${n2(node.x0)}" y="${n2(node.y0)}" width="${n2(node.x1 - node.x0)}" height="${n2(Math.max(node.y1 - node.y0, 1))}" rx="3" fill="${color}" opacity="${isPhase ? '0.9' : '0.7'}" ${tip(name, `${node.value ?? 0} items`)}></rect>`;
		if (node.y1 - node.y0 > 12) {
			const isLeft = node.x0 < width / 2;
			nodeOut += `<text x="${n2(isLeft ? node.x1 + 6 : node.x0 - 6)}" y="${n2((node.y0 + node.y1) / 2 + 4)}" text-anchor="${isLeft ? 'start' : 'end'}" fill="var(--sl-color-gray-3, #8b949e)" font-size="${isPhase ? 13 : 11}" font-weight="${isPhase ? 700 : 500}">${esc(name)} (${node.value ?? 0})</text>`;
		}
	}
	return shell(`<g fill="none">${linkOut}</g>${nodeOut}`);
}

const MONTHS = [
	'Jan',
	'Feb',
	'Mar',
	'Apr',
	'May',
	'Jun',
	'Jul',
	'Aug',
	'Sep',
	'Oct',
	'Nov',
	'Dec',
];
const DAY_LABELS = ['', 'Mon', '', 'Wed', '', 'Fri', ''];
const ONE_DAY = 86_400_000;

// A build has no container to measure, so the grid is laid out for the 1100px
// max width and the SVG scales down through its viewBox.
const HEAT_CELL = 17;
const HEAT_GAP = 3;
const HEAT_WEEKS = 52;

export function heatmapSvg(data: KanbanData): string {
	const dateCounts: Record<string, number> = {};
	for (const col of COLUMN_ORDER) {
		for (const item of data.columns[col] ?? []) {
			if (item.date)
				dateCounts[item.date] = (dateCounts[item.date] ?? 0) + 1;
		}
	}
	if (Object.keys(dateCounts).length === 0) return '';

	const cell = HEAT_CELL;
	const step = cell + HEAT_GAP;
	const marginLeft = 40;
	const marginTop = 28;
	const width = marginLeft + HEAT_WEEKS * step;
	const height = marginTop + 7 * step + 40;
	const fontSize = Math.max(cell * 0.55, 9);
	const maxCount = Math.max(...Object.values(dateCounts), 1);

	// Anchored on the snapshot's own date, not the build's: the grid then ends
	// where the data ends and the same input always draws the same chart.
	const today = new Date(data.generated_at);
	const start = new Date(today.getTime() - HEAT_WEEKS * 7 * ONE_DAY);
	start.setUTCDate(start.getUTCDate() - start.getUTCDay());

	let out = '';
	for (let d = 0; d < 7; d++) {
		if (!DAY_LABELS[d]) continue;
		out += `<text x="${marginLeft - 8}" y="${n2(marginTop + d * step + cell * 0.75)}" text-anchor="end" fill="var(--sl-color-gray-4, #6b7280)" font-size="${n2(fontSize)}">${DAY_LABELS[d]}</text>`;
	}

	for (let w = 0; w < HEAT_WEEKS; w++) {
		for (let d = 0; d < 7; d++) {
			const date = new Date(start.getTime() + (w * 7 + d) * ONE_DAY);
			if (date > today) continue;
			const dateStr = date.toISOString().slice(0, 10);
			const count = dateCounts[dateStr] ?? 0;
			const fill =
				count === 0
					? 'var(--sl-color-gray-5, #262626)'
					: `rgba(6, 182, 212, ${(0.25 + Math.min(count / maxCount, 1) * 0.75).toFixed(2)})`;
			const attrs =
				count > 0
					? `${tip(dateStr, `${count} item${count !== 1 ? 's' : ''} — click to view`)} data-kb-list-date="${dateStr}" data-kb-subtitle="${count} item${count !== 1 ? 's' : ''} created on this date" data-kb-accent="var(--sl-color-accent, #06b6d4)"`
					: `${tip(dateStr, 'No items')} data-kb-quiet`;
			out += `<rect x="${marginLeft + w * step}" y="${marginTop + d * step}" width="${cell}" height="${cell}" rx="${n2(Math.max(cell * 0.15, 2))}" fill="${fill}" ${attrs}></rect>`;
		}
	}

	let lastMonth = -1;
	for (let w = 0; w < HEAT_WEEKS; w++) {
		const m = new Date(start.getTime() + w * 7 * ONE_DAY).getUTCMonth();
		if (m === lastMonth) continue;
		lastMonth = m;
		out += `<text x="${marginLeft + w * step}" y="${marginTop - 10}" fill="var(--sl-color-gray-4, #6b7280)" font-size="${n2(fontSize)}">${MONTHS[m]}</text>`;
	}

	const legendY = height - 18;
	const legendX = width - 200;
	out += `<text x="${legendX}" y="${legendY + 10}" fill="var(--sl-color-gray-4, #6b7280)" font-size="${n2(fontSize)}">Less</text>`;
	const legendSteps = 5;
	const legendCell = cell * 0.7;
	for (let s = 0; s < legendSteps; s++) {
		const alpha = s === 0 ? 0 : 0.25 + (s / (legendSteps - 1)) * 0.75;
		out += `<rect x="${n2(legendX + 35 + s * (legendCell + 2))}" y="${legendY}" width="${n2(legendCell)}" height="${n2(legendCell)}" rx="2" fill="${s === 0 ? 'var(--sl-color-gray-5, #262626)' : `rgba(6, 182, 212, ${alpha.toFixed(2)})`}"></rect>`;
	}
	out += `<text x="${n2(legendX + 35 + legendSteps * (legendCell + 2) + 4)}" y="${legendY + 10}" fill="var(--sl-color-gray-4, #6b7280)" font-size="${n2(fontSize)}">More</text>`;

	const totalItems = Object.values(dateCounts).reduce((s, v) => s + v, 0);
	const totalDays = Object.keys(dateCounts).length;
	out += `<text x="${marginLeft}" y="${legendY + 10}" fill="var(--sl-color-gray-3, #8b949e)" font-size="${n2(fontSize)}">${totalItems} items across ${totalDays} days</text>`;

	return `<svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" class="kb-svg-block">${out}</svg>`;
}

const ASSIGNEE_COLORS = [
	'#06b6d4',
	'#8b5cf6',
	'#22c55e',
	'#f59e0b',
	'#ef4444',
	'#3b82f6',
	'#f97316',
	'#ec4899',
	'#14b8a6',
	'#6366f1',
];

export function assigneesSvg(data: KanbanData): { bars: string; donut: string } {
	const counts: Record<string, number> = {};
	let unassigned = 0;
	for (const col of COLUMN_ORDER) {
		for (const item of data.columns[col] ?? []) {
			if (item.assignees.length === 0) unassigned++;
			else
				for (const a of item.assignees) counts[a] = (counts[a] ?? 0) + 1;
		}
	}
	const sorted = Object.entries(counts)
		.sort((a, b) => b[1] - a[1])
		.slice(0, 10);
	if (unassigned > 0) sorted.push(['Unassigned', unassigned]);

	const barW = 500;
	const barH = sorted.length * 36 + 10;
	const maxCount = sorted[0]?.[1] ?? 1;
	const labelW = 120;
	const barAreaW = barW - labelW - 50;
	let bars = '';
	sorted.forEach(([name, count], i) => {
		const y = i * 36 + 5;
		const w = (count / maxCount) * barAreaW;
		bars += `<text x="${labelW - 8}" y="${y + 20}" text-anchor="end" fill="var(--sl-color-gray-3, #8b949e)" font-size="11" font-weight="500">${esc(name)}</text><rect x="${labelW}" y="${y + 6}" width="${n2(Math.max(w, 2))}" height="20" rx="4" fill="${ASSIGNEE_COLORS[i % ASSIGNEE_COLORS.length]}" opacity="0.8"></rect><text x="${n2(labelW + w + 8)}" y="${y + 20}" fill="var(--sl-color-text, #e6edf3)" font-size="11" font-weight="700">${count}</text>`;
	});

	const size = 200;
	const arcGen = arc<any>()
		.innerRadius(size * 0.35)
		.outerRadius(size / 2 - 4);
	const slices = pie<[string, number]>()
		.value((d) => d[1])
		.sort(null)(sorted)
		.map(
			(d) =>
				`<path d="${arcGen(d) ?? ''}" fill="${ASSIGNEE_COLORS[d.index % ASSIGNEE_COLORS.length]}" stroke="var(--sl-color-bg-nav, #111)" stroke-width="2" opacity="0.85"><title>${esc(d.data[0])}: ${d.data[1]}</title></path>`,
		)
		.join('');

	return {
		bars: `<svg viewBox="0 0 ${barW} ${barH}" class="kb-assignees-bars">${bars}</svg>`,
		donut: `<svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" class="kb-assignees-donut"><g transform="translate(${size / 2},${size / 2})">${slices}<text text-anchor="middle" y="-2" fill="var(--sl-color-text, #e6edf3)" font-size="20" font-weight="700">${sorted.length}</text><text text-anchor="middle" y="14" fill="var(--sl-color-gray-3, #8b949e)" font-size="8">CONTRIBUTORS</text></g></svg>`,
	};
}
