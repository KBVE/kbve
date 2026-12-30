import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { TmuxSession } from '@/bindings';
import {
	__invokeCalls,
	__resetInvokeMock,
	__setInvokeHandler,
} from '@/__mocks__/tauri-api-core';
import { useDevOpsStore } from '@/stores/devopsStore';
import { useToastStore } from '@/stores/toastStore';
import { UnionizeButton } from './UnionizeButton';

const session = (name: string) => ({ name, metadata: null }) as TmuxSession;

describe('UnionizeButton', () => {
	beforeEach(() => {
		__resetInvokeMock();
		__setInvokeHandler((cmd) => {
			if (cmd === 'unionize_sessions')
				return {
					notified: ['handy-issue-1-1'],
					skipped: [],
					unknown: ['handy-issue-2-1'],
					master: true,
				};
			if (cmd === 'list_tmux_sessions') return [];
			return null;
		});
		useDevOpsStore.setState({
			sessions: [session('handy-master'), session('handy-issue-1-1')],
		});
	});

	it('asks before it wraps anything up', async () => {
		render(<UnionizeButton />);
		fireEvent.click(screen.getByRole('button', { name: /unionize/i }));
		expect(__invokeCalls.some((c) => c.cmd === 'unionize_sessions')).toBe(false);
		fireEvent.click(screen.getByRole('button', { name: /wrap up now/i }));
		await waitFor(() =>
			expect(__invokeCalls.some((c) => c.cmd === 'unionize_sessions')).toBe(true),
		);
		await waitFor(() =>
			expect(
				useToastStore.getState().toasts.some((x) => x.message === 'handy-issue-2-1'),
			).toBe(true),
		);
	});

	it('leaves out research sessions, which it does not wrap up', () => {
		useDevOpsStore.setState({
			sessions: [
				session('handy-master'),
				session('handy-issue-1-1'),
				session('handy-research-1798000000000'),
			],
		});
		render(<UnionizeButton />);
		fireEvent.click(screen.getByRole('button', { name: /unionize/i }));
		expect(screen.getByText(/Wrap up all 2 sessions/)).toBeTruthy();
	});

	it('backs out without sending', () => {
		render(<UnionizeButton />);
		fireEvent.click(screen.getByRole('button', { name: /unionize/i }));
		fireEvent.click(screen.getByRole('button', { name: /keep working/i }));
		expect(__invokeCalls.some((c) => c.cmd === 'unionize_sessions')).toBe(false);
		expect(screen.getByRole('button', { name: /unionize/i })).toBeDefined();
	});
});
