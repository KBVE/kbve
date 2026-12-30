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

const api = vi.hoisted(() => ({
	fetchMyApplication: vi.fn(),
	fetchTaxonomy: vi.fn(),
	fetchVerticals: vi.fn(),
	submitApplication: vi.fn(),
}));
const store = vi.hoisted(() => ({
	get: vi.fn(),
	set: vi.fn(),
	remove: vi.fn(),
}));
vi.mock('../api/client', () => api);
vi.mock('../lib/persister', () => ({ jobboardStore: store }));
vi.mock('../lib/auth', () => ({
	useAuth: () => ({ user: { id: 'u1' }, loading: false }),
}));

const { ApplyPage } = await import('./apply');

const VERTICALS = { verticals: [{ id: 1, label: 'Game Development' }] };
const TAXONOMY = {
	vertical_id: 1,
	taxonomy: [
		{ id: 34, kind: 1, name: '2d-art', label: '2D Art' },
		{ id: 33, kind: 1, name: '3d-art', label: '3D Art' },
	],
};
const DRAFT = {
	caps: 1,
	verticalIds: [1],
	disciplineIds: [1, 33],
	headline: 'Pixels',
	about: 'I draw pixels',
};

function show() {
	const client = new QueryClient({
		defaultOptions: { queries: { retry: false } },
	});
	render(
		<QueryClientProvider client={client}>
			<ApplyPage />
		</QueryClientProvider>,
	);
}

const submit = () =>
	screen.getByText('Submit application') as HTMLButtonElement;

beforeEach(() => {
	api.fetchMyApplication.mockResolvedValue({ application: null });
	api.fetchVerticals.mockResolvedValue(VERTICALS);
	api.fetchTaxonomy.mockResolvedValue(TAXONOMY);
	api.submitApplication.mockResolvedValue({});
	store.get.mockResolvedValue(null);
});
afterEach(() => {
	cleanup();
	vi.resetAllMocks();
});

it('a saved draft drops the ids the API does not know and keeps the rest', async () => {
	store.get.mockResolvedValue(DRAFT);
	show();
	expect(await screen.findByText(/were removed/)).toBeTruthy();
	expect(screen.getByDisplayValue('Pixels')).toBeTruthy();
	fireEvent.click(screen.getByText('2D Art'));
	expect(screen.queryByText(/were removed/)).toBeNull();
	fireEvent.click(submit());
	await waitFor(() => expect(api.submitApplication).toHaveBeenCalled());
	const sent = api.submitApplication.mock.calls[0][0];
	expect(sent.vertical_ids).toEqual([1]);
	expect(sent.statement).toBe('I draw pixels');
	expect(sent.profile_draft.discipline_ids).toEqual([33, 34]);
});

it('a draft restored before the lists arrive is checked once they do', async () => {
	store.get.mockResolvedValue(DRAFT);
	let arrive = (_: typeof TAXONOMY) => {};
	api.fetchTaxonomy.mockReturnValue(
		new Promise((r) => {
			arrive = r;
		}),
	);
	show();
	await screen.findByDisplayValue('Pixels');
	expect(submit().disabled).toBe(true);
	arrive(TAXONOMY);
	expect(await screen.findByText(/were removed/)).toBeTruthy();
	expect(submit().disabled).toBe(false);
});

it('a taker cannot apply until the disciplines are there', async () => {
	store.get.mockResolvedValue({ ...DRAFT, disciplineIds: [] });
	api.fetchTaxonomy.mockRejectedValueOnce(new Error('down'));
	show();
	await screen.findByText('The disciplines could not be loaded.');
	expect(submit().disabled).toBe(true);
	fireEvent.click(screen.getByText('Try again'));
	expect(await screen.findByText('2D Art')).toBeTruthy();
	expect(submit().disabled).toBe(false);
});

it('nobody can apply until the verticals are there', async () => {
	store.get.mockResolvedValue({ ...DRAFT, caps: 2 });
	api.fetchVerticals.mockRejectedValueOnce(new Error('down'));
	show();
	await screen.findByText('The verticals could not be loaded.');
	expect(submit().disabled).toBe(true);
	fireEvent.click(screen.getByText('Try again'));
	expect(await screen.findByText('Game Development')).toBeTruthy();
	expect(submit().disabled).toBe(false);
});

it('both lists failing are both named', async () => {
	store.get.mockResolvedValue(DRAFT);
	api.fetchVerticals.mockRejectedValue(new Error('down'));
	api.fetchTaxonomy.mockRejectedValue(new Error('down'));
	show();
	await screen.findByText('The verticals could not be loaded.');
	await screen.findByText('The disciplines could not be loaded.');
	expect(submit().disabled).toBe(true);
	expect(screen.queryByText(/were removed/)).toBeNull();
});
