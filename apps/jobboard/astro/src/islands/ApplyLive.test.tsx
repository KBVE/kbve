// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import type { Gig } from '@web/api/types';

const api = vi.hoisted(() => ({
	applyToGig: vi.fn(),
	fetchMyGigApplications: vi.fn(),
	fetchMyPortfolio: vi.fn(),
}));
vi.mock('@web/api/client', () => api);
vi.mock('./boot', () => ({ bootSession: vi.fn() }));
vi.mock('@web/lib/auth', () => ({
	useAuth: () => ({ user: { id: 'u1', can_take: true }, loading: false }),
}));

const { ApplyLive } = await import('./ApplyLive');

afterEach(cleanup);

it('an application cannot be sent until the portfolio could be read', async () => {
	api.fetchMyGigApplications.mockResolvedValue({ applications: [] });
	api.fetchMyPortfolio.mockRejectedValueOnce(new Error('down'));
	api.fetchMyPortfolio.mockResolvedValue({
		portfolio: [{ id: 'p1', title: 'Reel' }],
	});
	const client = new QueryClient({
		defaultOptions: { queries: { retry: false } },
	});
	render(
		<QueryClientProvider client={client}>
			<ApplyLive gig={{ id: 'g1', status: 2, budget_type: 1 } as Gig} />
		</QueryClientProvider>,
	);
	const open = (await screen.findByText(
		'Apply to this gig',
	)) as HTMLButtonElement;
	await vi.waitFor(() => expect(open.disabled).toBe(false));
	fireEvent.click(open);
	await screen.findByText('The work you can show could not be loaded.');
	const send = screen.getByText('Send application') as HTMLButtonElement;
	expect(send.disabled).toBe(true);
	fireEvent.click(screen.getByText('Try again'));
	expect(await screen.findByText('Reel')).toBeTruthy();
	expect(send.disabled).toBe(false);
});
