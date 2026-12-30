import { describe, expect, it } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { useAuthStore } from '../stores/auth';
import { WaitingNotice } from './WaitingNotice';

describe('WaitingNotice', () => {
	it('shows only while a refresh is owed', () => {
		render(<WaitingNotice />);
		expect(screen.queryByRole('status')).toBeNull();
		act(() => useAuthStore.setState({ waiting: true }));
		expect(screen.getByRole('status').textContent).toContain(
			'You are still signed in',
		);
		act(() => useAuthStore.setState({ waiting: false }));
		expect(screen.queryByRole('status')).toBeNull();
	});
});
