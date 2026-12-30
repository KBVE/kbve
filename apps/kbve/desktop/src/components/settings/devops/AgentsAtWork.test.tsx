import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { TmuxSession } from '@/bindings';
import { useDevOpsStore } from '@/stores/devopsStore';
import { loadCached } from '@/lib/forgeCache';
import { __setInvokeHandler } from '@/__mocks__/tauri-api-core';
import { AgentsAtWork } from './AgentsAtWork';

vi.mock('@/lib/forgeCache', async (original) => ({
	...(await original<typeof import('@/lib/forgeCache')>()),
	loadCached: vi.fn(async () => null),
}));

const worker = {
	name: 'handy-mr-1006-1',
	attached: false,
	windows: 1,
	created: 0,
	metadata: {
		session: 'handy-mr-1006-1',
		issue_ref: 'kbve/workspace!1006',
		repo: 'kbve/workspace',
		worktree: null,
		agent_type: 'claude',
		machine_id: 'm',
		started_at: '',
	},
} as TmuxSession;

describe('AgentsAtWork', () => {
	beforeEach(() => __setInvokeHandler(() => []));

	it('opens the session behind a tile', () => {
		useDevOpsStore.setState({ sessions: [worker], openSession: null });
		render(<AgentsAtWork />);
		fireEvent.click(screen.getByText('!1006').closest('button') as HTMLElement);
		expect(useDevOpsStore.getState().openSession).toBe('handy-mr-1006-1');
	});

	it('shows a research session as research, not as a worker', () => {
		const name = 'handy-research-1798000000000';
		useDevOpsStore.setState({
			sessions: [{ ...worker, name, metadata: null }],
			openSession: null,
		});
		render(<AgentsAtWork />);
		expect(screen.getByText('0 worker(s), 1 research')).toBeTruthy();
		fireEvent.click(screen.getByRole('button', { name: /Research/ }));
		expect(useDevOpsStore.getState().openSession).toBe(name);
	});

	it('marks a research session done and still opens it', () => {
		const name = 'handy-research-1798000000000';
		const research = { ...worker, name, metadata: null };
		useDevOpsStore.setState({
			sessions: [{ ...research, activity: 'Running' }],
			openSession: null,
		});
		const { rerender } = render(<AgentsAtWork />);
		expect(screen.queryByText('done')).toBeNull();

		useDevOpsStore.setState({ sessions: [{ ...research, activity: 'Done' }] });
		rerender(<AgentsAtWork />);
		fireEvent.click(screen.getByText('done').closest('button') as HTMLElement);
		expect(useDevOpsStore.getState().openSession).toBe(name);
	});

	it('opens the reviewer that holds an MR waiting on review', async () => {
		const names = ['handy-master', 'handy-reviewer-1', 'handy-reviewer-2'];
		__setInvokeHandler((cmd) =>
			cmd === 'reviewer_claims'
				? [{ mr: 1173, reviewer: 'handy-reviewer-2' }]
				: null,
		);
		vi.mocked(loadCached).mockImplementation(async (kind) =>
			kind === 'mrs'
				? ({
						items: [
							{
								number: 1173,
								title: 'held',
								url: '',
								labels: ['status::needs-review'],
								head_branch: 'wt/issue-1',
							},
						],
					} as never)
				: null,
		);
		useDevOpsStore.setState({
			sessions: names.map((name) => ({ ...worker, name, metadata: null })),
			openSession: null,
		});
		render(<AgentsAtWork />);
		await waitFor(() =>
			expect(
				screen.getByText('!1173').closest('button')?.title,
			).toContain('handy-reviewer-2'),
		);
	});

	it('shows nothing when no agent is at work', () => {
		useDevOpsStore.setState({ sessions: [] });
		const { container } = render(<AgentsAtWork />);
		expect(container.firstChild).toBeNull();
	});
});
