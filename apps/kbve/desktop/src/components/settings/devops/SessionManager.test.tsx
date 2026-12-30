import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';

import { useDevOpsStore } from '@/stores/devopsStore';
import { SessionManager } from './SessionManager';

const SESSION = {
	name: 'handy-issue-1-1',
	attached: false,
	windows: 1,
	created: 0,
	metadata: null,
	status: 'Running',
	activity: null,
};

afterEach(cleanup);

describe('SessionManager while the session server is silent', () => {
	it('says so in place of an empty list', () => {
		useDevOpsStore.setState({
			sessions: [],
			sessionsError: 'not answering',
			sessionsLoading: false,
			isTmuxRunning: false,
		});
		render(<SessionManager />);
		expect(screen.getByText('not answering')).toBeTruthy();
		expect(screen.queryByText(/tmuxNotRunning|noSessions/)).toBeNull();
	});

	it('says so over the last known sessions', () => {
		useDevOpsStore.setState({
			sessions: [SESSION] as never,
			sessionsError: 'not answering',
			sessionsLoading: false,
			isTmuxRunning: true,
		});
		render(<SessionManager />);
		expect(screen.getByRole('alert').textContent).toContain(
			'not answering',
		);
		expect(screen.getByText('handy-issue-1-1')).toBeTruthy();
	});
});
