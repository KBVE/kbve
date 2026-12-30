// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
	cleanup,
	fireEvent,
	render,
	screen,
	waitFor,
} from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { GigApplication } from '../api/types';

const api = vi.hoisted(() => ({
	acceptGigApplication: vi.fn(),
	fetchGigApplications: vi.fn(),
	fetchMyGigApplications: vi.fn(),
	fetchMyGigs: vi.fn(),
	moveGigApplication: vi.fn(),
	RANKS: {},
	RANK_ORDER: [],
}));
vi.mock('../api/client', () => api);
vi.mock('../lib/auth', () => ({
	useAuth: () => ({ user: { id: 'u1', can_take: true, can_post: true } }),
}));

const { JobsView } = await import('./JobsView');

const application: GigApplication = {
	id: 'a1',
	gig_id: 'g1',
	gig_title: 'Pixel set',
	gig_status: 2,
	currency: 'USD',
	cover_message: 'I draw pixels',
	proposed_rate: 32000,
	proposed_rate_type: 1,
	status: 0,
	created_at: '2026-12-22T00:00:00.000Z',
	applicant: { handle: 'hand', headline: 'Pixels' },
	portfolio_items: [],
	engagement: null,
};
const accepted = (contract_id: string | null): GigApplication => ({
	...application,
	status: 2,
	engagement: {
		id: 'e1',
		status: 0,
		contract_id,
		arbiter_id: 'judge',
		agreed_rate: 20000,
	},
});

function show(
	mine: GigApplication[],
	applicants: GigApplication[],
	status = 2,
) {
	api.fetchMyGigApplications.mockResolvedValue({
		applications: mine,
		next_cursor: null,
	});
	api.fetchMyGigs.mockResolvedValue({
		gigs: [
			{ id: 'g1', title: 'My gig', status, applicant_count: applicants.length },
		],
		next_cursor: null,
	});
	api.fetchGigApplications.mockResolvedValue({
		applications: applicants,
		next_cursor: null,
	});
	const client = new QueryClient({
		defaultOptions: { queries: { retry: false } },
	});
	render(
		<QueryClientProvider client={client}>
			<JobsView />
		</QueryClientProvider>,
	);
}

afterEach(() => {
	cleanup();
	vi.clearAllMocks();
});

describe('JobsView', () => {
	it('links an accepted application to its contract on the market', async () => {
		show([accepted('c1')], []);
		const link = await screen.findByText('Open the contract');
		expect(link.getAttribute('href')).toBe(
			'https://kbve.com/market/contracts/view/?id=c1',
		);
		expect(screen.queryByText('Withdraw')).toBeNull();
	});

	it('accepts with the named total and the chosen arbiter', async () => {
		show([], [application]);
		api.acceptGigApplication.mockResolvedValue(accepted('c1'));
		fireEvent.click(await screen.findByText('1 applicant'));
		fireEvent.click(await screen.findByText('Accept'));
		const submit = screen.getByText('Accept and propose') as HTMLButtonElement;
		expect(submit.disabled).toBe(true);
		const arbiter = 'c0354000-0000-4000-8000-000000000003';
		fireEvent.change(screen.getByLabelText('Arbiter’s user id'), {
			target: { value: arbiter },
		});
		fireEvent.click(submit);
		await waitFor(() =>
			expect(api.acceptGigApplication).toHaveBeenCalledWith('a1', {
				arbiter_id: arbiter,
				agreed_rate: 32000,
			}),
		);
	});

	it('offers to finish an acceptance the wallet never confirmed', async () => {
		show([], [accepted(null)], 4);
		fireEvent.click(await screen.findByText('1 applicant'));
		api.acceptGigApplication.mockResolvedValue(accepted('c1'));
		fireEvent.click(await screen.findByText('Propose the $200 contract'));
		await waitFor(() =>
			expect(api.acceptGigApplication).toHaveBeenCalledWith('a1', {
				arbiter_id: 'judge',
				agreed_rate: 20000,
			}),
		);
		expect(screen.queryByText('Decline')).toBeNull();
	});

	it('reads the gig again when its cancelled contract reopened it', async () => {
		show([], [{ ...application, status: 1 }], 4);
		fireEvent.click(await screen.findByText('1 applicant'));
		api.fetchMyGigs.mockResolvedValue({
			gigs: [{ id: 'g1', title: 'My gig', status: 2, applicant_count: 1 }],
			next_cursor: null,
		});
		expect(await screen.findByText('Accept')).toBeTruthy();
		expect(screen.getByText('Open')).toBeTruthy();
	});

	it('offers no second acceptance on a filled gig', async () => {
		show([], [{ ...application, gig_status: 4 }], 4);
		fireEvent.click(await screen.findByText('1 applicant'));
		expect(await screen.findByText('Shortlist')).toBeTruthy();
		expect(screen.queryByText('Accept')).toBeNull();
	});
});
