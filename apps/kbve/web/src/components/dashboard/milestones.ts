import type { KanbanData, KanbanItem, KanbanMilestone } from './kanbanData';

export type MilestoneStatus = 'shipped' | 'active' | 'planned';

export interface MilestoneIssue {
	number: number;
	title: string;
	url: string;
	resolved: boolean;
	/** The day it was resolved, or the day it was opened while it is open. */
	date: string;
}

export interface MilestoneView {
	title: string;
	slug: string;
	description: string;
	status: MilestoneStatus;
	quarter: string | null;
	due: string | null;
	open: number;
	closed: number;
	issues: MilestoneIssue[];
}

export const STATUS_LABEL: Record<MilestoneStatus, string> = {
	shipped: 'Shipped',
	active: 'In progress',
	planned: 'Planned',
};

export const milestoneSlug = (title: string): string =>
	title
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-|-$/g, '');

export function quarterOf(date: string | null): string | null {
	const m = date?.match(/^(\d{4})-(\d{2})/);
	return m ? `Q${Math.ceil(Number(m[2]) / 3)} ${m[1]}` : null;
}

/** Closed in GitLab is shipped; open with any issue resolved is under way;
 *  open with nothing resolved yet is planned. */
export function statusOf(m: KanbanMilestone): MilestoneStatus {
	if (m.state === 'CLOSED') return 'shipped';
	return m.closed > 0 ? 'active' : 'planned';
}

/** Milestones in due order, each with its most recently moved issues. */
export function milestoneViews(board: KanbanData, latest = 3): MilestoneView[] {
	const issues = Object.values(board.columns)
		.flat()
		.filter((i): i is KanbanItem & { milestone: string } => i.type === 'ISSUE' && !!i.milestone);
	return (board.milestones ?? []).map((m) => ({
		title: m.title,
		slug: milestoneSlug(m.title),
		description: m.description,
		status: statusOf(m),
		quarter: quarterOf(m.due),
		due: m.due,
		open: m.open,
		closed: m.closed,
		issues: issues
			.filter((i) => i.milestone === m.title)
			.map((i) => {
				const resolved = i.state === 'CLOSED';
				return { number: i.number, title: i.title, url: i.url, resolved, date: (resolved && i.closed) || i.date };
			})
			.sort((a, b) => b.date.localeCompare(a.date) || b.number - a.number)
			.slice(0, latest),
	}));
}
