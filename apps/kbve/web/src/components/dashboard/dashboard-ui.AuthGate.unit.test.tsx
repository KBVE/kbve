// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';
import '@testing-library/jest-dom/vitest';
import { atom } from 'nanostores';
import { AuthGate } from './dashboard-ui';

type AuthState = 'loading' | 'authenticated' | 'unauthenticated' | 'forbidden';

function renderGate(state: AuthState) {
	const $authState = atom<AuthState>(state);
	const initAuth = vi.fn();
	const utils = render(
		<AuthGate
			$authState={$authState}
			initAuth={initAuth}
			noun="deployments"
			refusedBy="ArgoCD">
			<div data-testid="children-tree">child-content</div>
		</AuthGate>,
	);
	return { ...utils, initAuth };
}

describe('AuthGate', () => {
	beforeEach(() => {
		vi.clearAllMocks();
	});

	it('renders the spinner branch when authState is "loading"', () => {
		renderGate('loading');
		expect(screen.getByText('Loading deployments…')).toBeInTheDocument();
		expect(screen.queryByTestId('children-tree')).not.toBeInTheDocument();
	});

	it('renders the sign-in branch when authState is "unauthenticated"', () => {
		renderGate('unauthenticated');
		expect(screen.getByRole('heading', { name: 'Sign in to view deployments' })).toBeInTheDocument();
		expect(screen.getByRole('link', { name: 'Sign in' })).toHaveAttribute('href', '/login/');
		expect(screen.queryByTestId('children-tree')).not.toBeInTheDocument();
	});

	it('renders the forbidden branch when authState is "forbidden"', () => {
		renderGate('forbidden');
		expect(screen.getByRole('heading', { name: 'Staff access required' })).toBeInTheDocument();
		expect(screen.getByText(/ArgoCD refused this account/)).toBeInTheDocument();
		expect(screen.queryByTestId('children-tree')).not.toBeInTheDocument();
	});

	it('renders children when authState is "authenticated"', () => {
		renderGate('authenticated');
		expect(screen.getByTestId('children-tree')).toBeInTheDocument();
		expect(screen.getByText('child-content')).toBeInTheDocument();
	});

	it('fires initAuth() exactly once on mount', () => {
		const { initAuth } = renderGate('loading');
		expect(initAuth).toHaveBeenCalledTimes(1);
	});

	it('renders the fallback instead of the spinner when loading', () => {
		const $authState = atom<AuthState>('loading');
		render(
			<AuthGate
				$authState={$authState}
				initAuth={vi.fn()}
				noun="deployments"
			refusedBy="ArgoCD"
				fallback={<div data-testid="skeleton">ghost</div>}>
				<div data-testid="children-tree">child-content</div>
			</AuthGate>,
		);
		expect(screen.getByTestId('skeleton')).toBeInTheDocument();
		expect(screen.queryByText(/Loading/)).not.toBeInTheDocument();
		expect(screen.queryByTestId('children-tree')).not.toBeInTheDocument();
	});

	it('renders nothing while loading when fallback is null', () => {
		const $authState = atom<AuthState>('loading');
		const { container } = render(
			<AuthGate
				$authState={$authState}
				initAuth={vi.fn()}
				noun="deployments"
			refusedBy="ArgoCD"
				fallback={null}>
				<div data-testid="children-tree">child-content</div>
			</AuthGate>,
		);
		expect(container).toBeEmptyDOMElement();
	});
});
