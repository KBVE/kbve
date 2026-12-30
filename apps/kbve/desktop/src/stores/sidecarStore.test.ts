import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
	__invokeCalls,
	__resetInvokeMock,
	__setInvokeHandler,
} from '../__mocks__/tauri-api-core';
import { listeningAccount, setListeningAccount } from '@/lib/listeningAccount';
import { useAuthStore } from './auth';
import { useSidecarStore } from './sidecarStore';

const h = vi.hoisted(() => ({
	on: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock('@tauri-apps/api/event', () => ({
	listen: async (name: string, cb: (event: { payload: unknown }) => void) => {
		h.on.set(name, cb);
		return () => h.on.delete(name);
	},
}));

const calls = () => __invokeCalls.map((c) => c.cmd);

const status = (error: string | null) => ({
	connected: false,
	in_voice: false,
	listening: false,
	guild_name: null,
	channel_name: null,
	error,
});

describe('quickStartDiscord', () => {
	beforeEach(() => {
		__resetInvokeMock();
		vi.restoreAllMocks();
		useSidecarStore.setState({
			discordConnected: false,
			discordLoading: false,
		});
	});

	it('says so when the sidecar is not built', async () => {
		__setInvokeHandler((cmd) =>
			cmd === 'discord_get_status'
				? status('Discord voice unavailable')
				: undefined,
		);
		await useSidecarStore.getState().quickStartDiscord();
		expect(calls()).toEqual(['discord_get_status']);
		expect(useSidecarStore.getState().discordProblem).toBe(
			'Discord voice unavailable',
		);
		expect(useSidecarStore.getState().discordLoading).toBe(false);
	});

	it('goes on to the token when the sidecar is there', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		__setInvokeHandler((cmd) =>
			cmd === 'discord_get_status' ? status(null) : false,
		);
		await useSidecarStore.getState().quickStartDiscord();
		expect(calls()).toEqual(['discord_get_status', 'discord_has_token']);
	});
});

type Auth = Parameters<typeof useAuthStore.setState>[0];
const signedIn = (id: string) =>
	useAuthStore.setState({
		phase: 'authed',
		user: { id },
		session: {},
	} as Auth);
const signedOut = () =>
	useAuthStore.setState({
		phase: 'anon',
		user: null,
		session: null,
		restored: false,
	});

describe('listening', () => {
	/** What the native side answers to a start. */
	let start: () => unknown;
	const starts = () =>
		__invokeCalls.filter((c) => c.cmd === 'discord_start_conversation');
	const state = () => useSidecarStore.getState();
	const settled = () => state().autoListen();

	beforeEach(async () => {
		__resetInvokeMock();
		localStorage.clear();
		signedOut();
		start = () => 'started';
		__setInvokeHandler((cmd) => {
			switch (cmd) {
				case 'discord_start_conversation':
					return start();
				case 'discord_get_status':
					return { ...status(null), connected: true };
				case 'discord_is_conversation_running':
					return false;
				case 'get_sidecar_quick_config':
					return {
						discord_auto_conversation: true,
						last_discord_guild_id: 'g',
						last_discord_channel_id: 'c',
					};
				default:
					return undefined;
			}
		});
		useSidecarStore.setState({
			discordConnected: true,
			discordInVoice: false,
			discordConversationRunning: false,
			discordProblem: null,
			discordUnheard: null,
			lastDiscordGuildId: 'g',
			lastDiscordChannelId: 'c',
		});
	});
	afterEach(() => state().cleanup());

	const refused = () => {
		throw 'Your sign-in is no longer valid. Sign in again.';
	};

	it('shows why a quick start does not listen, then listens after the sign-in', async () => {
		setListeningAccount('user-1');
		signedIn('user-1');
		await state().initialize();
		start = refused;
		await state().quickStartDiscord();
		expect(state().discordInVoice).toBe(true);
		expect(state().discordConversationRunning).toBe(false);
		expect(state().discordProblem).toContain('no longer valid');

		signedOut();
		start = () => 'started';
		__invokeCalls.length = 0;
		signedIn('user-1');
		await settled();
		expect(starts().map((c) => c.args)).toEqual([{ account: 'user-1' }]);
		expect(state().discordConversationRunning).toBe(true);
		expect(state().discordProblem).toBeNull();
	});

	it('never starts by itself for another person', async () => {
		setListeningAccount('user-1');
		await state().initialize();
		useSidecarStore.setState({ discordInVoice: true });
		signedIn('user-2');
		await settled();
		expect(starts()).toEqual([]);
		expect(state().discordProblem).toContain('Press Join');
		expect(listeningAccount()).toBe('user-1');
	});

	it('does not take a fresh sign-in as the account of an older app run', async () => {
		signedIn('user-2');
		await state().initialize();
		useSidecarStore.setState({ discordInVoice: true });
		await settled();
		expect(listeningAccount()).toBeNull();
		expect(starts()).toEqual([]);
	});

	it('takes the account of a session restored from an older app run', async () => {
		signedIn('user-1');
		useAuthStore.setState({ restored: true });
		await state().initialize();
		expect(listeningAccount()).toBe('user-1');
	});

	it('stays off after a sign-in when auto conversation is off or she is not in voice', async () => {
		setListeningAccount('user-1');
		await state().initialize();
		signedIn('user-1');
		await settled();
		signedOut();
		useSidecarStore.setState({
			discordInVoice: true,
			discordAutoConversation: false,
		});
		signedIn('user-1');
		await settled();
		expect(starts()).toEqual([]);
	});

	it('remembers the account that switches listening on', async () => {
		signedIn('user-2');
		await state().setDiscordAutoConversation(false);
		expect(listeningAccount()).toBeNull();
		await state().setDiscordAutoConversation(true);
		expect(listeningAccount()).toBe('user-2');
	});

	const flags = () =>
		__invokeCalls
			.filter((c) => c.cmd === 'set_sidecar_quick_config_flag')
			.map((c) => c.args);

	it('joins and listens with one press, and comes back on the next start', async () => {
		signedIn('user-1');
		useSidecarStore.setState({ discordAutoConversation: false });
		await state().joinDiscord();
		expect(state().discordInVoice).toBe(true);
		expect(state().discordConversationRunning).toBe(true);
		expect(state().discordQuickConnect).toBe(true);
		expect(flags()).toEqual([
			{ key: 'discord_auto_conversation', value: true },
			{ key: 'discord_quick_connect', value: true },
		]);
	});

	it('tries only the listening again when she is already in voice', async () => {
		signedIn('user-1');
		useSidecarStore.setState({ discordInVoice: true });
		await state().joinDiscord();
		expect(calls()).not.toContain('discord_connect');
		expect(state().discordConversationRunning).toBe(true);
	});

	it('leaves the old channel before it joins another', async () => {
		signedIn('user-1');
		useSidecarStore.setState({
			discordInVoice: true,
			discordConversationRunning: true,
		});
		vi.useFakeTimers();
		try {
			const joined = state().joinDiscord({
				guildId: 'g2',
				guildName: 'G2',
				channelId: 'c2',
				channelName: 'C2',
			});
			await vi.runAllTimersAsync();
			await joined;
		} finally {
			vi.useRealTimers();
		}
		const order = calls().filter((c) =>
			['discord_disconnect', 'discord_connect'].includes(c),
		);
		expect(order[0]).toBe('discord_disconnect');
		expect(state().lastDiscordChannelId).toBe('c2');
	});

	it('stays out after Leave, on the next start too', async () => {
		await state().leaveDiscord();
		expect(calls()).toContain('discord_disconnect');
		expect(state().discordQuickConnect).toBe(false);
		expect(state().discordAutoConversation).toBe(false);
	});

	it('does not join at the start when only one of the old switches was on', async () => {
		__setInvokeHandler((cmd) =>
			cmd === 'get_sidecar_quick_config'
				? {
						discord_quick_connect: true,
						discord_auto_conversation: false,
						last_discord_guild_id: 'g',
						last_discord_channel_id: 'c',
					}
				: cmd === 'discord_get_status'
					? { ...status(null), connected: true }
					: undefined,
		);
		await state().initialize();
		expect(calls()).not.toContain('discord_connect');
	});

	it('keeps the error of a voice channel that could not be joined', async () => {
		__setInvokeHandler((cmd) => {
			if (cmd === 'discord_connect') throw 'no permission';
			return undefined;
		});
		await state().quickStartDiscord();
		expect(state().discordProblem).toBe(
			'Could not join the voice channel: no permission',
		);
		expect(state().discordInVoice).toBe(false);
	});

	it('shows local listening as off once its loop has ended', async () => {
		await state().initialize();
		const phase = h.on.get('onichan-conversation-state');
		phase?.({ payload: 'listening' });
		expect(state().onichanConversationRunning).toBe(true);
		phase?.({ payload: 'stopped' });
		expect(state().onichanConversationRunning).toBe(false);
	});

	it('keeps why someone was not heard until she stops, or for a minute', async () => {
		await state().initialize();
		vi.useFakeTimers();
		try {
			h.on.get('discord-unheard')?.({ payload: 'not_staff' });
			expect(state().discordUnheard).toBe('not_staff');
			vi.advanceTimersByTime(60_000);
			expect(state().discordUnheard).toBeNull();
			h.on.get('discord-unheard')?.({ payload: 'staff_off' });
			h.on.get('discord-conversation-state')?.({ payload: 'stopped' });
			expect(state().discordUnheard).toBeNull();
		} finally {
			vi.useRealTimers();
		}
	});
});
