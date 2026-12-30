import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it } from 'vitest';
import {
	__invokeCalls,
	__resetInvokeMock,
	__setInvokeHandler,
} from '../../../__mocks__/tauri-api-core';
import { useSidecarStore } from '@/stores/sidecarStore';
import { DiscordSettings } from './DiscordSettings';

let hasToken: boolean;
let staff: boolean;
let say: () => unknown;

const calls = () => __invokeCalls.map((c) => c.cmd);
const box = () => screen.getByLabelText('What Amy says') as HTMLInputElement;

beforeEach(() => {
	__resetInvokeMock();
	hasToken = true;
	staff = false;
	say = () => null;
	__setInvokeHandler((cmd, args) => {
		switch (cmd) {
			case 'discord_has_token':
				return hasToken;
			case 'say_in_discord':
				return say();
			case 'discord_hears_staff':
				return staff;
			case 'discord_set_hears_staff':
				staff = (args as { enabled: boolean }).enabled;
				return undefined;
			default:
				return undefined;
		}
	});
	useSidecarStore.setState({
		discordInVoice: true,
		discordConversationRunning: true,
		discordLoading: false,
		discordProblem: null,
		discordUnheard: null,
		discordHearsStaff: false,
		lastDiscordGuildId: 'g',
		lastDiscordChannelId: 'c',
		lastDiscordChannelName: 'Stream',
	});
});
afterEach(__resetInvokeMock);

it('offers one button: Join when out, Leave when in', async () => {
	useSidecarStore.setState({
		discordInVoice: false,
		discordConversationRunning: false,
	});
	render(<DiscordSettings />);
	await waitFor(() =>
		expect(
			(screen.getByRole('button', { name: 'Join' }) as HTMLButtonElement)
				.disabled,
		).toBe(false),
	);
	expect(screen.queryByRole('button', { name: 'Leave' })).toBeNull();
	expect(box().disabled).toBe(true);
	act(() =>
		useSidecarStore.setState({
			discordInVoice: true,
			discordConversationRunning: true,
		}),
	);
	expect(screen.getByRole('button', { name: 'Leave' })).toBeTruthy();
	expect(screen.queryByRole('button', { name: 'Join' })).toBeNull();
	expect(screen.getByText('In Stream, listening')).toBeTruthy();
});

it('says a typed line on Enter and clears the box', async () => {
	render(<DiscordSettings />);
	fireEvent.change(box(), { target: { value: ' hello ' } });
	fireEvent.keyDown(box(), { key: 'Enter' });
	await waitFor(() => expect(box().value).toBe(''));
	expect(
		__invokeCalls.find((c) => c.cmd === 'say_in_discord')?.args,
	).toEqual({ text: 'hello' });
});

it('says a typed line even while she cannot hear', async () => {
	useSidecarStore.setState({ discordConversationRunning: false });
	render(<DiscordSettings />);
	fireEvent.change(box(), { target: { value: 'hello' } });
	fireEvent.click(screen.getByRole('button', { name: 'Say' }));
	await waitFor(() => expect(calls()).toContain('say_in_discord'));
});

it('keeps a line that was not said and tells why', async () => {
	say = () => {
		throw 'the voice did not load';
	};
	render(<DiscordSettings />);
	fireEvent.change(box(), { target: { value: 'hello' } });
	fireEvent.keyDown(box(), { key: 'Enter' });
	expect((await screen.findByRole('alert')).textContent).toBe(
		'Not said: the voice did not load',
	);
	expect(box().value).toBe('hello');
});

it('says she cannot hear, why, and offers to try again', () => {
	useSidecarStore.setState({
		discordConversationRunning: false,
		discordProblem: 'You are signed out.',
	});
	render(<DiscordSettings />);
	expect(screen.getByText(/she cannot hear anyone/)).toBeTruthy();
	expect(screen.getByRole('alert').textContent).toBe('You are signed out.');
	expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();
});

it('says why someone who spoke got no answer', () => {
	useSidecarStore.setState({ discordUnheard: 'staff_off' });
	render(<DiscordSettings />);
	expect(screen.getByRole('status').textContent).toContain('switched off');
});

it('asks for a token before anything else', async () => {
	hasToken = false;
	useSidecarStore.setState({
		discordInVoice: false,
		discordConversationRunning: false,
	});
	render(<DiscordSettings />);
	expect(await screen.findByLabelText('Bot token')).toBeTruthy();
	expect(
		(screen.getByRole('button', { name: 'Join' }) as HTMLButtonElement)
			.disabled,
	).toBe(true);
});

it('saves whether staff are answered', async () => {
	render(<DiscordSettings />);
	const check = screen.getByRole('checkbox') as HTMLInputElement;
	await waitFor(() => expect(calls()).toContain('discord_hears_staff'));
	await act(async () => {});
	fireEvent.click(check);
	await waitFor(() => expect(staff).toBe(true));
	expect(check.checked).toBe(true);
});
