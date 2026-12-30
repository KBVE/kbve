// @vitest-environment jsdom
import { QueryClient } from '@tanstack/react-query';
import { PersistQueryClientProvider } from '@tanstack/react-query-persist-client';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';

const fetchAuthMe = vi.hoisted(() => vi.fn());
vi.mock('../api/client', () => ({ fetchAuthMe }));
vi.mock('./session', () => ({
	signOut: vi.fn(),
	useClaims: () => ({ userId: 'u1', email: null, username: 'hand' }),
}));
vi.mock('@kbve/astro/auth/useSession', () => ({
	useSession: () => ({ ready: true, authenticated: true, userId: 'u1' }),
}));

const { useAuth } = await import('./auth');

function Probe() {
	const { loading, hasCapability, error } = useAuth();
	return (
		<p>{loading ? 'loading' : error ? 'unknown' : `vetted ${hasCapability}`}</p>
	);
}

function show() {
	let restored = () => {};
	const restore = new Promise<undefined>((r) => (restored = () => r(undefined)));
	render(
		<PersistQueryClientProvider
			client={
				new QueryClient({ defaultOptions: { queries: { retry: false } } })
			}
			persistOptions={{
				persister: {
					persistClient: async () => {},
					restoreClient: () => restore,
					removeClient: async () => {},
				},
			}}>
			<Probe />
		</PersistQueryClientProvider>,
	);
	return restored;
}

afterEach(cleanup);

it('a member is not judged while the saved cache is being restored', async () => {
	fetchAuthMe.mockResolvedValue({ talent_profile: true, client_profile: false });
	const restored = show();
	expect(screen.getByText('loading')).toBeTruthy();
	restored();
	await waitFor(() => expect(screen.getByText('vetted true')).toBeTruthy());
});

it('an account that could not be read is unknown, not unvetted', async () => {
	fetchAuthMe.mockRejectedValue(new Error('down'));
	show()();
	await waitFor(() => expect(screen.getByText('unknown')).toBeTruthy());
});
