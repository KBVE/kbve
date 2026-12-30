import { expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

const now = Math.floor(Date.now() / 1000);

vi.mock('@/bindings', () => ({
	commands: {
		gitlabAllowances: vi.fn(async () => [
			{
				caller: 'app',
				host: 'gitlab.com',
				limit: 100,
				remaining: 96,
				resets_at: now + 30,
				held_until: null,
				seen_at: now,
			},
			{
				caller: 'worker',
				host: 'gitlab.com',
				limit: null,
				remaining: 0,
				resets_at: null,
				held_until: now + 30,
				seen_at: now - 120,
			},
		]),
	},
}));

import { GitLabAllowances } from './GitLabAllowances';

it('shows what each token has left and which one waits', async () => {
	render(<GitLabAllowances />);
	expect(await screen.findByText('96 of 100 left')).toBeTruthy();
	const meters = screen.getAllByRole('meter');
	expect(meters).toHaveLength(1);
	expect(meters[0].getAttribute('aria-valuenow')).toBe('96');
	expect(screen.getByText('Workers')).toBeTruthy();
	expect(screen.getByText('seen 2m ago')).toBeTruthy();
	expect(screen.getByRole('status').textContent).toContain(
		'Rate limited, no calls until',
	);
});
