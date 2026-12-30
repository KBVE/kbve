// No React and no browser-only imports: the astro frontmatter lays the charts
// out at build time and the client binder reads the same rows back, so this
// module has to load in both without dragging either side's dependencies in.

export interface KanbanItem {
	type: 'ISSUE' | 'PULL_REQUEST';
	number: number;
	title: string;
	state: string;
	url: string;
	assignees: string[];
	labels: string[];
	matrix?: string | null;
	date: string;
	closed?: string | null;
	milestone?: string | null;
}

export interface KanbanMilestone {
	title: string;
	description: string;
	state: 'OPEN' | 'CLOSED';
	start: string | null;
	due: string | null;
	url: string;
	open: number;
	closed: number;
}

export interface KanbanData {
	generated_at: string;
	project: { title: string; url: string; total_items: number };
	summary: Record<string, number>;
	columns: Record<string, KanbanItem[]>;
	milestones?: KanbanMilestone[];
}

export const COLUMN_COLORS: Record<string, string> = {
	Theory: '#8b5cf6',
	AI: '#06b6d4',
	Todo: '#3b82f6',
	Backlog: '#6366f1',
	Error: '#ef4444',
	Support: '#f59e0b',
	Staging: '#f97316',
	Review: '#eab308',
	Done: '#22c55e',
};

export const COLUMN_ORDER = [
	'Theory',
	'AI',
	'Todo',
	'Backlog',
	'Error',
	'Support',
	'Staging',
	'Review',
	'Done',
];

export function labelColor(label: string): string {
	let hash = 0;
	for (let i = 0; i < label.length; i++) {
		hash = label.charCodeAt(i) + ((hash << 5) - hash);
	}
	return `hsl(${Math.abs(hash) % 360}, 55%, 55%)`;
}

export const KANBAN_DATA_ID = 'kanban-data';

// The page embeds the board once so the charts, board and browser all read the
// copy that came with the HTML instead of each fetching
// /data/dashboard/kanban.json again.
export function readKanbanData(doc: Document = document): KanbanData | null {
	const text = doc.getElementById(KANBAN_DATA_ID)?.textContent;
	if (!text) return null;
	try {
		return JSON.parse(text) as KanbanData;
	} catch {
		return null;
	}
}

// Only what the readers use. matrix/milestone are in the source file but no
// chart, row or modal shows them.
export function embeddedKanbanJson(data: KanbanData): string {
	const columns: Record<string, KanbanItem[]> = {};
	for (const [col, items] of Object.entries(data.columns)) {
		columns[col] = items.map((i) => ({
			type: i.type,
			number: i.number,
			title: i.title,
			state: i.state,
			url: i.url,
			assignees: i.assignees,
			labels: i.labels,
			date: i.date,
		}));
	}
	// `<` is escaped so a title containing "</script>" cannot end the block.
	return JSON.stringify({
		generated_at: data.generated_at,
		project: data.project,
		summary: data.summary,
		columns,
	}).replace(/</g, '\\u003c');
}
