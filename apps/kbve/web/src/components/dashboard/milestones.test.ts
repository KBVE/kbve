import { describe, expect, it } from 'vitest';
import type { KanbanData, KanbanMilestone } from './kanbanData';
import { milestoneSlug, milestoneViews, quarterOf, statusOf } from './milestones';

const ms = (over: Partial<KanbanMilestone>): KanbanMilestone => ({
	title: 'M',
	description: '',
	state: 'OPEN',
	start: null,
	due: '2026-12-31',
	url: 'u',
	open: 0,
	closed: 0,
	...over,
});

const item = (number: number, state: string, milestone: string | null, date: string, closed: string | null = null) => ({
	type: 'ISSUE' as const,
	number,
	title: `t${number}`,
	state,
	url: '',
	assignees: [],
	labels: [],
	date,
	closed,
	milestone,
});

describe('milestones', () => {
	it('reads status from GitLab state and progress', () => {
		expect(statusOf(ms({ state: 'CLOSED' }))).toBe('shipped');
		expect(statusOf(ms({ closed: 1, open: 3 }))).toBe('active');
		expect(statusOf(ms({ open: 3 }))).toBe('planned');
	});

	it('names quarters from the due date', () => {
		expect(quarterOf('2026-03-31')).toBe('Q1 2026');
		expect(quarterOf('2027-11-01')).toBe('Q4 2027');
		expect(quarterOf(null)).toBeNull();
	});

	it('slugs titles for anchors', () => {
		expect(milestoneSlug('kbve.com/git mirror')).toBe('kbve-com-git-mirror');
	});

	it('lists the most recently moved issues of each milestone', () => {
		const board: KanbanData = {
			generated_at: '',
			project: { title: '', url: '', total_items: 0 },
			summary: {},
			columns: {
				Backlog: [item(5, 'OPEN', 'M', '2026-11-10'), item(6, 'OPEN', null, '2026-11-21')],
				Done: [item(3, 'CLOSED', 'M', '2026-10-01', '2026-11-20'), item(2, 'CLOSED', 'M', '2026-10-01', '2026-10-05')],
			},
			milestones: [ms({ open: 1, closed: 2 })],
		};
		const [v] = milestoneViews(board, 2);
		expect(v.status).toBe('active');
		expect(v.issues.map((i) => [i.number, i.resolved, i.date])).toEqual([
			[3, true, '2026-11-20'],
			[5, false, '2026-11-10'],
		]);
	});

	it('is empty for a board without milestones', () => {
		expect(milestoneViews({ generated_at: '', project: { title: '', url: '', total_items: 0 }, summary: {}, columns: {} })).toEqual([]);
	});
});
