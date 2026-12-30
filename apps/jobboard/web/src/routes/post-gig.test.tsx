// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
	cleanup,
	fireEvent,
	render,
	screen,
	waitFor,
} from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

vi.mock('../lib/auth', () => ({
	useAuth: () => ({ user: { id: 'u1', can_post: true }, loading: false }),
}));
const TAXONOMY = {
	vertical_id: 1,
	taxonomy: [{ id: 34, kind: 1, name: '2d-art', label: '2D Art' }],
};
const fetchMock = vi.fn<typeof fetch>();
const assign = vi.fn();

beforeEach(() => {
	fetchMock.mockReset();
	fetchMock.mockImplementation(async (_url, init) =>
		Response.json(init?.method === 'POST' ? { id: 'new-gig' } : TAXONOMY),
	);
	vi.stubGlobal('fetch', fetchMock);
	vi.stubGlobal('location', { assign });
});

const { PostGigPage } = await import('./post-gig');

function show() {
	const client = new QueryClient({
		defaultOptions: { queries: { retry: false } },
	});
	render(
		<QueryClientProvider client={client}>
			<PostGigPage />
		</QueryClientProvider>,
	);
}

afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

it('a gig is posted in cents with the tag that was picked', async () => {
	show();
	fireEvent.click(await screen.findByText('2D Art'));
	fireEvent.change(screen.getByPlaceholderText(/Pixel-art character set/), {
		target: { value: 'Tagged' },
	});
	fireEvent.change(screen.getByPlaceholderText(/One line/), {
		target: { value: 'A summary' },
	});
	const [min, max] = screen.getAllByRole('spinbutton');
	fireEvent.change(min, { target: { value: '10.50' } });
	fireEvent.change(max, { target: { value: '20' } });
	fireEvent.click(screen.getByText('Publish gig'));
	await waitFor(() => expect(assign).toHaveBeenCalledWith('/gigs/new-gig'));
	const [url, init] = fetchMock.mock.calls.find(
		([, i]) => i?.method === 'POST',
	)!;
	expect(url).toBe('/api/gigs');
	expect(JSON.parse(String(init!.body))).toMatchObject({
		title: 'Tagged',
		budget_min: 1050,
		budget_max: 2000,
		tag_ids: [34],
	});
});

it('a gig cannot be posted until its tags could be read', async () => {
	fetchMock.mockRejectedValueOnce(new Error('down'));
	show();
	await screen.findByText(
		'The disciplines, tools and skills could not be loaded.',
	);
	const publish = screen.getByText('Publish gig') as HTMLButtonElement;
	expect(publish.disabled).toBe(true);
	fireEvent.click(screen.getByText('Try again'));
	expect(await screen.findByText('2D Art')).toBeTruthy();
	expect(publish.disabled).toBe(false);
});
