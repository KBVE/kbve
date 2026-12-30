// @vitest-environment jsdom
import { act, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const session = vi.hoisted(() => ({
	signedIn: false,
	settled: false,
	needsUsername: false,
	userId: null as string | null,
}));

vi.mock('../lib/auth', () => ({ useKbveSession: () => ({ ...session }) }));
vi.mock('../lib/session', () => ({ accessToken: async () => 'token' }));
vi.mock('../lib/queryClient', () => ({ queryClient: { clear: vi.fn() } }));
vi.mock('../lib/loginReadiness', () => ({
	reconcileCache: async () => 'kept',
	ensureSessionReady: async () => {},
}));

const { PostAuthGate } = await import('./PostAuthGate');

function signIn(over: Partial<typeof session> = {}) {
	Object.assign(session, {
		signedIn: true,
		settled: true,
		userId: 'u1',
		...over,
	});
}

describe('PostAuthGate', () => {
	beforeEach(() => {
		Object.assign(session, {
			signedIn: false,
			settled: false,
			needsUsername: false,
			userId: null,
		});
	});
	afterEach(() => vi.useRealTimers());

	it('sends a fresh sign-in on / to the dashboard', async () => {
		const go = vi.fn();
		const view = render(<PostAuthGate pathname="/" go={go} />);
		signIn();
		view.rerender(<PostAuthGate pathname="/" go={go} />);
		await waitFor(() => expect(go).toHaveBeenCalledWith('/dashboard'));
		expect(go).toHaveBeenCalledTimes(1);
	});

	it('finishes the redirect though go changes identity every render', async () => {
		const go = vi.fn();
		const view = render(<PostAuthGate pathname="/" go={(to) => go(to)} />);
		signIn();
		view.rerender(<PostAuthGate pathname="/" go={(to) => go(to)} />);
		view.rerender(<PostAuthGate pathname="/" go={(to) => go(to)} />);
		await waitFor(() => expect(go).toHaveBeenCalledWith('/dashboard'));
	});

	it('leaves a sign-in on another page where it is', async () => {
		const go = vi.fn();
		const view = render(<PostAuthGate pathname="/gigs" go={go} />);
		signIn();
		view.rerender(<PostAuthGate pathname="/gigs" go={go} />);
		await act(() => new Promise((r) => setTimeout(r, 500)));
		expect(go).not.toHaveBeenCalled();
	});

	it('leaves a visitor already signed in at load on /', async () => {
		signIn();
		const go = vi.fn();
		render(<PostAuthGate pathname="/" go={go} />);
		await act(() => new Promise((r) => setTimeout(r, 500)));
		expect(go).not.toHaveBeenCalled();
	});

	it('sends an account without a username to /login from any page', async () => {
		const go = vi.fn();
		const view = render(<PostAuthGate pathname="/gigs" go={go} />);
		signIn({ needsUsername: true });
		view.rerender(<PostAuthGate pathname="/gigs" go={go} />);
		await waitFor(() => expect(go).toHaveBeenCalledWith('/login'));
	});
});
