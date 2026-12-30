import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

const h = vi.hoisted(() => ({
	dismissed: [] as string[],
	takeovers: [] as number[],
	held: [] as object[],
	prs: [] as object[],
	ticketError: null as string | null,
	approvals: [] as [string, number][],
	answer: (_: { status: string; data?: string; error?: string }) => {},
}));

vi.mock('@/bindings', () => ({
	commands: {
		listGithubIssues: vi.fn(async () =>
			h.ticketError
				? { status: 'error', error: h.ticketError }
				: { status: 'ok', data: h.held },
		),
		listGithubPrs: vi.fn(async () => ({ status: 'ok', data: h.prs })),
		devopsWorkflows: vi.fn(async () => ({
			status: 'ok',
			data: [
				h.takeovers.includes(1163)
					? {
							id: 'review:kbve/workspace!1163',
							kind: 'TakeoverUnderway',
							title: '!1163 Draft: kbve-context',
							detail: 'Asked the master 0m ago',
							url: 'https://gitlab.com/x/-/merge_requests/1163',
							session: null,
							at: null,
						}
					: {
							id: 'review:kbve/workspace!1163',
							kind: 'ReviewLimit',
							title: '!1163 Draft: kbve-context',
							detail: 'Review limit reached',
							url: 'https://gitlab.com/x/-/merge_requests/1163',
							session: null,
							at: null,
						},
				{
					id: 'permission:handy-issue-1-1',
					kind: 'Permission',
					title: 'kbve/workspace#1 asks for permission',
					detail: 'Do you want to proceed?',
					url: null,
					session: 'handy-issue-1-1',
					at: null,
				},
				{
					id: 'n1',
					kind: 'OwnerNote',
					title: '!1064',
					detail: 'merge by hand or allow a round',
					url: null,
					session: null,
					at: Math.floor(Date.now() / 1000) - 120,
				},
			].filter(Boolean),
		})),
		devopsRequestTakeover: vi.fn(async (iid: number) => {
			h.takeovers.push(iid);
			return { status: 'ok', data: null };
		}),
		devopsApproveTicket: vi.fn((repo: string, issue: number) => {
			h.approvals.push([repo, issue]);
			return new Promise((resolve) => {
				h.answer = resolve;
			});
		}),
		devopsDismissWorkflow: vi.fn(async (id: string) => {
			h.dismissed.push(id);
			return { status: 'ok', data: null };
		}),
	},
}));
vi.mock('@/lib/forgeCache', () => ({
	loadActiveRepo: vi.fn(async () => 'kbve/workspace'),
}));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import { commands } from '@/bindings';
import { useDevOpsStore } from '@/stores/devopsStore';
import { mrNumber } from '@/lib/workflows';
import { WorkflowsPanel } from './WorkflowsPanel';

describe('WorkflowsPanel', () => {
	beforeEach(() => {
		h.dismissed = [];
		h.takeovers = [];
		h.held = [];
		h.prs = [];
		h.ticketError = null;
		h.approvals = [];
		useDevOpsStore.setState({ openSession: null });
	});

	it('groups what waits on the owner and acts on each', async () => {
		render(<WorkflowsPanel />);
		await screen.findByText('!1163 Draft: kbve-context');
		expect(screen.getByText('Do you want to proceed?')).toBeTruthy();
		expect(screen.getByText('2m ago')).toBeTruthy();

		fireEvent.click(screen.getByRole('button', { name: 'Open session' }));
		expect(useDevOpsStore.getState().openSession).toBe('handy-issue-1-1');

		fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
		await waitFor(() => expect(screen.queryByText('!1064')).toBeNull());
		expect(h.dismissed).toEqual(['n1']);
	});

	it('moves a taken-over mr out of reach of a second click', async () => {
		render(<WorkflowsPanel />);
		fireEvent.click(await screen.findByRole('button', { name: 'Take over' }));
		await screen.findByText('Asked the master 0m ago');
		expect(h.takeovers).toEqual([1163]);
		expect(screen.queryByRole('button', { name: 'Take over' })).toBeNull();
		expect(screen.queryByText('Review limit reached')).toBeNull();
		expect(screen.getByText('Takeover asked of the master')).toBeTruthy();
		expect(mrNumber('review:kbve/workspace!12')).toBe(12);
		expect(mrNumber('n1')).toBeNull();
	});

	it('lists the tickets and merge requests held for the owner', async () => {
		const created_at = new Date().toISOString();
		h.held = [
			{ number: 470, title: 'map: slow tiles', url: 'u', labels: ['hold::owner'], created_at },
		];
		h.prs = [
			{ number: 1400, title: 'held one', url: 'u', labels: ['hold::owner'], created_at },
			{ number: 1163, title: 'listed above', url: 'u', labels: ['hold::owner'], created_at },
			{ number: 1401, title: 'not held', url: 'u', labels: [], created_at },
		];
		render(<WorkflowsPanel />);
		await screen.findByText('#470 map: slow tiles');
		expect(screen.getAllByRole('button', { name: 'Approve' })).toHaveLength(1);
		expect(screen.getByRole('button', { name: 'Open ticket' })).toBeTruthy();
		expect(screen.getByText('!1400 held one')).toBeTruthy();
		expect(screen.queryByText('!1163 listed above')).toBeNull();
		expect(screen.queryByText('!1401 not held')).toBeNull();
		expect(screen.getByRole('heading', { level: 2 }).textContent).toBe(
			'Waiting on you 5',
		);
	});

	it('approves a held ticket once and drops it from the list', async () => {
		h.held = [
			{ number: 470, title: 'map', url: 'u', labels: [], created_at: '' },
		];
		render(<WorkflowsPanel />);
		const button = await screen.findByRole('button', { name: 'Approve' });
		fireEvent.click(button);
		fireEvent.click(button);
		expect(h.approvals).toEqual([['kbve/workspace', 470]]);
		expect(
			screen.getByRole<HTMLButtonElement>('button', { name: 'Approving…' })
				.disabled,
		).toBe(true);

		h.held = [];
		const reads = vi.mocked(commands.listGithubIssues).mock.calls.length;
		h.answer({ status: 'ok', data: '#470 approved' });
		await waitFor(() => expect(screen.queryByText('#470 map')).toBeNull());
		await waitFor(() =>
			expect(
				vi.mocked(commands.listGithubIssues).mock.calls.length,
			).toBeGreaterThan(reads),
		);
	});

	it('shows why an approval failed and lets it be tried again', async () => {
		h.held = [
			{ number: 470, title: 'map', url: 'u', labels: [], created_at: '' },
		];
		render(<WorkflowsPanel />);
		fireEvent.click(await screen.findByRole('button', { name: 'Approve' }));
		h.answer({ status: 'error', error: 'GitLab said no' });
		await screen.findByText('GitLab said no');
		fireEvent.click(screen.getByRole('button', { name: 'Approve' }));
		expect(h.approvals).toHaveLength(2);
		expect(screen.queryByText('GitLab said no')).toBeNull();
	});

	it('says when the held tickets could not be read', async () => {
		h.ticketError = 'GitLab asked us to wait';
		render(<WorkflowsPanel />);
		await screen.findByText('GitLab asked us to wait');
		expect(screen.getByText('Do you want to proceed?')).toBeTruthy();
	});
});
