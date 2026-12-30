// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ClusterApp } from '@kbve/proto/platform-schema';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));
vi.mock('@react-three/fiber', () => ({ Canvas: () => null }));
vi.mock('./ClusterScene', () => ({ default: () => null }));
vi.mock('./clusterService', () => ({
	fetchAppHistory: vi.fn(),
	runAppAction: vi.fn(),
}));

import { fetchAppHistory, runAppAction } from './clusterService';
import { AppRow } from './ClusterMap';

const app: ClusterApp = {
	name: 'cilium',
	health: 'Healthy',
	sync: 'Synced',
	revision: '',
	synced_at: 0,
	operation: '',
	operation_started_at: 0,
	reconciled_at: 0,
};
const entries = [
	{ id: 69, revisions: ['1.20.4', 'e69aa2abeaad7bff'] },
	{ id: 68, revisions: ['1.20.3', 'f77a8b2970000000'] },
];

const open = async () => {
	render(<AppRow app={app} manage now={0} />);
	fireEvent.click(screen.getByRole('button', { name: 'History' }));
	return (await screen.findByText(/#68/)).textContent;
};

describe('AppRow history', () => {
	beforeEach(() => vi.clearAllMocks());

	it("names every source's revision and rolls back on the second press", async () => {
		vi.mocked(fetchAppHistory).mockResolvedValue({ entries, autoSync: false });
		expect(await open()).toBe('#68 1.20.3 · f77a8b2');
		fireEvent.click(screen.getByRole('button', { name: 'Roll back' }));
		expect(runAppAction).not.toHaveBeenCalled();
		fireEvent.click(screen.getByRole('button', { name: 'Confirm roll back to #68' }));
		expect(runAppAction).toHaveBeenCalledWith('cilium', { kind: 'rollback', id: 68 });
	});

	it('offers no rollback while auto-sync is on, and says why', async () => {
		vi.mocked(fetchAppHistory).mockResolvedValue({ entries, autoSync: true });
		await open();
		expect(screen.queryByRole('button', { name: 'Roll back' })).toBeNull();
		expect(screen.getByText(/Auto-sync is on/)).toBeTruthy();
	});
});
