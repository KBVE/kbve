import { beforeEach, describe, expect, it } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { Delivery, SessionChoice } from '@/bindings';
import {
	__invokeCalls,
	__resetInvokeMock,
	__setInvokeHandler,
} from '@/__mocks__/tauri-api-core';
import { useSessionMessages } from '@/stores/sessionMessages';
import { SessionMessageBox } from './SessionMessageBox';

const SESSION = 'handy-issue-1-1';
const asked: SessionChoice = {
	question: ['Bash command', 'Proceed?'],
	options: [
		{ number: 1, label: 'Yes' },
		{ number: 2, label: 'No' },
	],
};

const calls = (cmd: string) => __invokeCalls.filter((c) => c.cmd === cmd);
const box = () => screen.getByRole<HTMLInputElement>('textbox');

function backend(delivery: () => unknown, choice: SessionChoice | null = null) {
	__setInvokeHandler((cmd) =>
		cmd === 'get_session_choice' ? choice : delivery(),
	);
}

function say(text: string) {
	fireEvent.change(box(), { target: { value: text } });
	fireEvent.keyDown(box(), { key: 'Enter' });
}

describe('SessionMessageBox', () => {
	beforeEach(() => {
		__resetInvokeMock();
		sessionStorage.clear();
		useSessionMessages.setState({ bySession: {} });
	});

	it('says a message was sent and clears the box', async () => {
		backend((): Delivery => ({ state: 'sent' }));
		render(<SessionMessageBox sessionName={SESSION} />);
		say(' fix it ');
		await screen.findByText('Sent.');
		expect(box().value).toBe('');
		expect(calls('send_session_message')[0].args).toEqual({
			sessionName: SESSION,
			text: 'fix it',
		});
		expect(calls('send_tmux_command')).toEqual([]);
	});

	it('keeps the text of a refused message and says why', async () => {
		backend(
			(): Delivery => ({
				state: 'not_sent',
				reason: 'no agent is running, only zsh',
			}),
		);
		render(<SessionMessageBox sessionName={SESSION} />);
		say('ls');
		await screen.findByText('Not sent: no agent is running, only zsh');
		expect(box().value).toBe('ls');
	});

	it('does not repeat a message that may have arrived', async () => {
		backend(() => {
			throw new Error('the app lost it');
		});
		render(<SessionMessageBox sessionName={SESSION} />);
		say('fix it');
		await screen.findByText(/Unknown whether it was sent: the app lost it/);
		expect(screen.getByText('fix it')).toBeTruthy();
		expect(box().value).toBe('');
		fireEvent.keyDown(box(), { key: 'Enter' });
		expect(calls('send_session_message')).toHaveLength(1);
	});

	it('keeps a send and its outcome while the view is closed', async () => {
		let finish: (d: Delivery) => void = () => {};
		backend(() => new Promise<Delivery>((done) => (finish = done)));
		const view = render(<SessionMessageBox sessionName={SESSION} />);
		say('fix it');
		view.unmount();
		render(<SessionMessageBox sessionName={SESSION} />);
		expect(box().disabled).toBe(true);
		finish({ state: 'not_sent', reason: 'busy' });
		await screen.findByText('Not sent: busy');
		expect(box().value).toBe('fix it');
	});

	describe('a message that may have arrived', () => {
		const lost: Delivery = { state: 'unknown', reason: 'no answer' };
		const warned = (text: string) => {
			expect(screen.getByText(text)).toBeTruthy();
			expect(
				screen.getByText(/Unknown whether it was sent: no answer/),
			).toBeTruthy();
		};
		async function lose(choice: SessionChoice | null = null) {
			backend(() => lost, choice);
			const view = render(<SessionMessageBox sessionName={SESSION} />);
			say('deploy now');
			await screen.findByText('deploy now');
			return view;
		}

		it.each<Delivery>([
			{ state: 'sent' },
			{ state: 'not_sent', reason: 'it has changed' },
		])('stays when a prompt is answered: $state', async (delivery) => {
			await lose(asked);
			backend(() => delivery, asked);
			fireEvent.click(
				await screen.findByRole('button', { name: '1. Yes' }),
			);
			await screen.findByText(/^(Sent\.|Not sent: it has changed)$/);
			warned('deploy now');
		});

		it.each<Delivery>([
			{ state: 'sent' },
			{ state: 'not_sent', reason: 'busy' },
		])('stays when another is sent: $state', async (delivery) => {
			await lose();
			backend(() => delivery);
			say('and then?');
			await screen.findByText(/^(Sent\.|Not sent: busy)$/);
			warned('deploy now');
		});

		it('stays beside a second one', async () => {
			await lose();
			say('and then?');
			await screen.findByText('and then?');
			expect(screen.getByText('deploy now')).toBeTruthy();
			expect(screen.getAllByText(/Unknown whether/)).toHaveLength(2);
		});

		it('stays with its own session when the view changes', async () => {
			const view = await lose();
			view.rerender(<SessionMessageBox sessionName="handy-other" />);
			expect(screen.queryByText('deploy now')).toBeNull();
			view.rerender(<SessionMessageBox sessionName={SESSION} />);
			warned('deploy now');
			view.unmount();
			render(<SessionMessageBox sessionName={SESSION} />);
			warned('deploy now');
		});

		it('stays when the app is reloaded', async () => {
			await lose();
			const kept = sessionStorage.getItem('kbve-session-messages')!;
			act(() => useSessionMessages.setState({ bySession: {} }));
			expect(screen.queryByText('deploy now')).toBeNull();
			sessionStorage.setItem('kbve-session-messages', kept);
			await act(() => useSessionMessages.persist.rehydrate());
			warned('deploy now');
		});

		it('is also one the app was sending when it was reloaded', async () => {
			backend(() => new Promise(() => {}));
			render(<SessionMessageBox sessionName={SESSION} />);
			say('deploy now');
			await act(() => useSessionMessages.persist.rehydrate());
			await screen.findByText(/the app was reloaded meanwhile/);
			expect(screen.getByText('deploy now')).toBeTruthy();
			expect(box().value).toBe('');
			expect(box().disabled).toBe(false);
		});

		it('goes when it is dismissed', async () => {
			await lose();
			fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
			expect(screen.queryByText('deploy now')).toBeNull();
			expect(screen.queryByText(/Unknown whether/)).toBeNull();
		});
	});

	it('answers a prompt only with one of its own options', async () => {
		backend((): Delivery => ({ state: 'sent' }), asked);
		render(<SessionMessageBox sessionName={SESSION} />);
		fireEvent.change(box(), { target: { value: 'a draft' } });
		fireEvent.click(await screen.findByRole('button', { name: '2. No' }));
		await waitFor(() =>
			expect(calls('answer_session_choice')[0]?.args).toEqual({
				sessionName: SESSION,
				asked,
				number: 2,
			}),
		);
		await screen.findByText('Sent.');
		expect(calls('send_session_message')).toEqual([]);
		expect(box().value).toBe('a draft');
	});

	it('shows the prompt that took the place of the one answered', async () => {
		let now = asked;
		__setInvokeHandler((cmd) => {
			if (cmd === 'get_session_choice') return now;
			now = { ...asked, question: ['rm -rf notes', 'Proceed?'] };
			return { state: 'not_sent', reason: 'it no longer asks this' };
		});
		render(<SessionMessageBox sessionName={SESSION} />);
		fireEvent.click(await screen.findByRole('button', { name: '1. Yes' }));
		await screen.findByText('Not sent: it no longer asks this');
		await screen.findByText(/rm -rf notes/);
		expect(calls('answer_session_choice')).toHaveLength(1);
	});

	it('points to the terminal for a prompt without numbers', async () => {
		backend(() => null, { question: ['Trust it?'], options: [] });
		render(<SessionMessageBox sessionName={SESSION} />);
		await screen.findByText(/no numbered options/);
	});
});
