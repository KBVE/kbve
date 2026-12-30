import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';

const h = vi.hoisted(() => ({
	refresh: vi.fn(async () => {}),
	spawn: { status: 'ok' } as { status: string; error?: string },
	labels: [] as string[],
}));

vi.mock('@/bindings', () => ({
	commands: {
		spawnAgent: vi.fn(async () => h.spawn),
		agentVoiceAnnounce: vi.fn(async () => {}),
		isTmuxRunning: vi.fn(async () => ({ status: 'ok', data: false })),
	},
}));
vi.mock('@/lib/forgeCache', () => ({
	loadActiveRepo: vi.fn(async () => null),
	saveActiveRepo: vi.fn(),
}));
vi.mock('@/hooks/useForgeList', () => ({
	useForgeList: () => ({
		items: [
			{
				number: 470,
				title: 'map: slow tiles',
				state: 'open',
				labels: h.labels,
				author: 'a',
				url: 'u',
				created_at: '',
				updated_at: '',
			},
		],
		auth: null,
		error: null,
		loading: false,
		refresh: h.refresh,
	}),
}));
vi.mock('./ForgeBoardList', () => ({
	ForgeBoardList: ({
		items,
		error,
		renderItem,
	}: {
		items: object[];
		error: string | null;
		renderItem: (entry: { item: object }) => ReactNode;
	}) => (
		<>
			{error}
			{renderItem({ item: items[0] })}
		</>
	),
}));

import { commands } from '@/bindings';
import { useDevOpsStore } from '@/stores/devopsStore';
import { IssueQueue } from './IssueQueue';

describe('IssueQueue', () => {
	beforeEach(() => {
		vi.clearAllMocks();
		h.spawn = { status: 'ok' };
		h.labels = [];
	});

	it('says that starting a held ticket approves it', () => {
		h.labels = ['hold::owner'];
		render(<IssueQueue repoPath="/repo" />);
		expect(
			screen.getByTitle(/^Approve this held ticket and start/),
		).toBeTruthy();
		expect(screen.queryByTitle(/^Start a worker/)).toBeNull();
	});

	it('has every ticket list read again after a start, refused or not', async () => {
		h.spawn = { status: 'error', error: 'another heavy worker runs' };
		const before = useDevOpsStore.getState().ticketsTouched;
		render(<IssueQueue repoPath="/repo" />);
		fireEvent.click(screen.getByTitle(/^Start a worker/));
		await screen.findByText('another heavy worker runs');
		await waitFor(() => expect(h.refresh).toHaveBeenCalledTimes(1));
		expect(useDevOpsStore.getState().ticketsTouched).toBe(before + 1);
		expect(commands.spawnAgent).toHaveBeenCalledTimes(1);
	});
});
