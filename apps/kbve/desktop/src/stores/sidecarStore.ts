import { create } from 'zustand';
import { subscribeWithSelector } from 'zustand/middleware';
import { commands } from '@/bindings';
import { startConversation } from '@/lib/startConversation';
import { listeningAccount, setListeningAccount } from '@/lib/listeningAccount';
import { useAuthStore } from './auth';
import { listen, UnlistenFn } from '@tauri-apps/api/event';

export interface DiscordState {
	connected: boolean;
	in_voice: boolean;
	listening: boolean;
	guild_name: string | null;
	channel_name: string | null;
	error: string | null;
}

export interface DiscordChannel {
	guildId: string;
	guildName: string;
	channelId: string;
	channelName: string;
}

export interface OnichanState {
	active: boolean;
	mode: string;
	local_llm_loaded: boolean;
	local_tts_loaded: boolean;
}

export interface MemoryState {
	is_running: boolean;
	model_loaded: boolean;
	total_memories: number;
}

/** Why someone who spoke in the channel got no answer. */
export type Unheard = 'staff_off' | 'not_staff' | 'unchecked';

const UNHEARD_FOR_MS = 60_000;
let unheardTimer: ReturnType<typeof setTimeout> | undefined;
let listening: Promise<void> = Promise.resolve();

const SIGNED_OUT = 'You are signed out. She starts listening after you sign in again.';
const NOT_THIS_ACCOUNT =
	'She joins by herself only for the account that last pressed Join. Press Join to use this one.';

const signedInId = () => useAuthStore.getState().user?.id ?? null;

interface SidecarStore {
	// LLM state
	llmLoaded: boolean;
	llmModelName: string | null;
	llmLoading: boolean;

	// TTS state
	ttsLoaded: boolean;
	ttsLoading: boolean;

	// Discord state
	discordConnected: boolean;
	discordInVoice: boolean;
	discordGuild: string | null;
	discordChannel: string | null;
	discordConversationRunning: boolean;
	discordLoading: boolean;
	/** Why voice or listening did not start. */
	discordProblem: string | null;
	discordUnheard: Unheard | null;
	discordHearsStaff: boolean;

	// Onichan state
	onichanActive: boolean;
	onichanMode: string;
	onichanConversationRunning: boolean;

	// Memory sidecar state
	memoryRunning: boolean;
	memoryModelLoaded: boolean;
	memoryModelId: string | null;
	memoryCount: number;
	memoryLoading: boolean;

	// Last-used quick-start config
	lastLlmModelId: string | null;
	lastTtsModelId: string | null;
	lastDiscordGuildId: string | null;
	lastDiscordChannelId: string | null;
	lastDiscordGuildName: string | null;
	lastDiscordChannelName: string | null;
	lastEmbeddingModelId: string | null;
	discordQuickConnect: boolean;
	discordAutoConversation: boolean;
	onichanAutoConversation: boolean;
	quickConfigLoaded: boolean;

	// Actions
	initialize: () => Promise<void>;
	refresh: () => Promise<void>;
	cleanup: () => void;

	// Quick-config actions
	loadQuickConfig: () => Promise<void>;
	saveQuickConfigField: (key: string, value: string | null) => Promise<void>;
	setDiscordAutoConversation: (enabled: boolean) => Promise<void>;
	setOnichanAutoConversation: (enabled: boolean) => Promise<void>;

	// LLM actions
	loadLlm: (modelId: string) => Promise<void>;
	unloadLlm: () => Promise<void>;
	setLlmLoading: (loading: boolean) => void;
	quickStartLlm: () => Promise<void>;

	// TTS actions
	loadTts: (modelId: string) => Promise<void>;
	unloadTts: () => Promise<void>;
	setTtsLoading: (loading: boolean) => void;
	quickStartTts: () => Promise<void>;

	// Discord actions
	updateDiscordState: (state: Partial<DiscordState>) => void;
	setDiscordConversationRunning: (running: boolean) => void;
	/** Joins the chosen channel and listens there; both come back on the next app start. */
	joinDiscord: (channel?: DiscordChannel) => Promise<void>;
	/** Stops listening, leaves, and stays out on the next app start. */
	leaveDiscord: () => Promise<void>;
	quickStartDiscord: () => Promise<void>;
	/** Starts listening without a press, only for the account that last switched it on. */
	autoListen: () => Promise<void>;
	setDiscordProblem: (problem: string | null) => void;
	setDiscordUnheard: (why: Unheard | null) => void;
	loadDiscordHearsStaff: () => Promise<void>;
	setDiscordHearsStaff: (enabled: boolean) => Promise<void>;

	// Onichan actions
	updateOnichanState: (state: Partial<OnichanState>) => void;
	setOnichanConversationRunning: (running: boolean) => void;

	// Memory actions
	updateMemoryState: (state: Partial<MemoryState>) => void;
	quickStartMemory: () => Promise<void>;
	quickStopMemory: () => Promise<void>;

	// Internal
	_unlisteners: UnlistenFn[];
	_setUnlisteners: (unlisteners: UnlistenFn[]) => void;
}

export const useSidecarStore = create<SidecarStore>()(
	subscribeWithSelector((set, get) => ({
		// Initial state
		llmLoaded: false,
		llmModelName: null,
		llmLoading: false,

		ttsLoaded: false,
		ttsLoading: false,

		discordConnected: false,
		discordInVoice: false,
		discordGuild: null,
		discordChannel: null,
		discordConversationRunning: false,
		discordLoading: false,
		discordProblem: null,
		discordUnheard: null,
		discordHearsStaff: false,

		onichanActive: false,
		onichanMode: 'local',
		onichanConversationRunning: false,

		memoryRunning: false,
		memoryModelLoaded: false,
		memoryModelId: null,
		memoryCount: 0,
		memoryLoading: false,

		// Quick-config defaults
		lastLlmModelId: null,
		lastTtsModelId: null,
		lastDiscordGuildId: null,
		lastDiscordChannelId: null,
		lastDiscordGuildName: null,
		lastDiscordChannelName: null,
		lastEmbeddingModelId: null,
		discordQuickConnect: false,
		discordAutoConversation: false,
		onichanAutoConversation: false,
		quickConfigLoaded: false,

		_unlisteners: [],
		_setUnlisteners: (unlisteners) => set({ _unlisteners: unlisteners }),

		// Initialize: fetch current state and set up event listeners
		initialize: async () => {
			const { refresh, loadQuickConfig, _setUnlisteners } = get();

			// First, fetch current state from backend
			await refresh();
			await loadQuickConfig();

			const {
				discordQuickConnect,
				discordAutoConversation,
				lastDiscordGuildId,
				lastDiscordChannelId,
				discordInVoice,
				quickStartDiscord,
				onichanAutoConversation,
				onichanConversationRunning,
			} = get();
			const account = signedInId();
			if (
				get().discordAutoConversation &&
				useAuthStore.getState().restored &&
				account &&
				!listeningAccount()
			)
				setListeningAccount(account);
			const offAuth = useAuthStore.subscribe((now, before) => {
				if (now.phase === 'authed' && before.phase !== 'authed')
					void get().autoListen();
			});
			if (
				discordQuickConnect &&
				discordAutoConversation &&
				lastDiscordGuildId &&
				lastDiscordChannelId &&
				!discordInVoice
			) {
				quickStartDiscord();
			}
			// Set up event listeners for state changes
			const unlisteners: UnlistenFn[] = [
				offAuth,
				await listen<string>('discord-conversation-state', (event) => {
					const running = event.payload !== 'stopped';
					set({
						discordConversationRunning: running,
						...(running && { discordProblem: null }),
					});
					if (!running) get().setDiscordUnheard(null);
				}),
				await listen<Unheard>('discord-unheard', (event) =>
					get().setDiscordUnheard(event.payload),
				),
				await listen<string>('onichan-conversation-state', (event) =>
					set({
						onichanConversationRunning: event.payload !== 'stopped',
					}),
				),
			];

			if (onichanAutoConversation && !onichanConversationRunning) {
				const r = await commands.onichanStartConversation();
				if (r.status === 'ok')
					set({
						onichanConversationRunning:
							await commands.onichanIsConversationRunning(),
					});
				else
					console.error('Failed to resume continuous conversation:', r.error);
			}

			// Listen for onichan state changes
			const unlistenOnichan = await listen<OnichanState>(
				'onichan-state',
				(event) => {
					set({
						onichanActive: event.payload.active,
						onichanMode: event.payload.mode,
						llmLoaded: event.payload.local_llm_loaded,
						ttsLoaded: event.payload.local_tts_loaded,
					});
				},
			);
			unlisteners.push(unlistenOnichan);

			// Listen for discord state changes
			const unlistenDiscord = await listen<DiscordState>(
				'discord-state',
				(event) => {
					set({
						discordConnected: event.payload.connected,
						discordInVoice: event.payload.in_voice,
						discordGuild: event.payload.guild_name ?? null,
						discordChannel: event.payload.channel_name ?? null,
					});
				},
			);
			unlisteners.push(unlistenDiscord);

			// Listen for memory state changes
			const unlistenMemory = await listen<MemoryState>(
				'memory-status',
				(event) => {
					set({
						memoryRunning: event.payload.is_running,
						memoryModelLoaded: event.payload.model_loaded,
						memoryModelId: null, // MemoryState doesn't include model ID
						memoryCount: event.payload.total_memories,
					});
				},
			);
			unlisteners.push(unlistenMemory);

			// Listen for model download completion (triggers refresh)
			const unlistenDownload = await listen(
				'onichan-model-download-complete',
				() => {
					refresh();
				},
			);
			unlisteners.push(unlistenDownload);

			_setUnlisteners(unlisteners);
		},

		// Refresh all state from backend
		refresh: async () => {
			try {
				// Fetch LLM/TTS state
				const llmLoadedRes = await commands.isLocalLlmLoaded();
				const llmLoaded =
					llmLoadedRes.status === 'ok' ? llmLoadedRes.data : false;
				const ttsLoadedRes = await commands.isLocalTtsLoaded();
				const ttsLoaded =
					ttsLoadedRes.status === 'ok' ? ttsLoadedRes.data : false;

				// Fetch Discord state
				const discordStatus = await commands.discordGetStatus();
				const discordConversationRunning =
					await commands.discordIsConversationRunning();

				// Fetch Onichan state
				const onichanActive = await commands.onichanIsActive();
				const onichanMode = await commands.onichanGetMode();
				const onichanConversationRunning =
					await commands.onichanIsConversationRunning();

				// Fetch Memory state
				const memoryStatusResult = await commands.getMemoryStatus();
				const memoryStatus =
					memoryStatusResult.status === 'ok'
						? memoryStatusResult.data
						: null;

				set({
					llmLoaded,
					ttsLoaded,
					discordConnected: discordStatus.connected,
					discordInVoice: discordStatus.in_voice,
					discordGuild: discordStatus.guild_name ?? null,
					discordChannel: discordStatus.channel_name ?? null,
					discordConversationRunning,
					onichanActive,
					onichanMode,
					onichanConversationRunning,
					memoryRunning: memoryStatus?.is_running ?? false,
					memoryModelLoaded: memoryStatus?.model_loaded ?? false,
					memoryModelId: null, // MemoryStatus doesn't include model ID
				});
			} catch (error) {
				console.error('Failed to refresh sidecar state:', error);
			}
		},

		// Cleanup event listeners
		cleanup: () => {
			const { _unlisteners } = get();
			_unlisteners.forEach((unlisten) => unlisten());
			set({ _unlisteners: [] });
		},

		// Load persisted quick-start config from backend
		loadQuickConfig: async () => {
			try {
				const config = await commands.getSidecarQuickConfig();
				set({
					lastLlmModelId: config.last_llm_model_id ?? null,
					lastTtsModelId: config.last_tts_model_id ?? null,
					lastDiscordGuildId: config.last_discord_guild_id ?? null,
					lastDiscordChannelId:
						config.last_discord_channel_id ?? null,
					lastDiscordGuildName:
						config.last_discord_guild_name ?? null,
					lastDiscordChannelName:
						config.last_discord_channel_name ?? null,
					lastEmbeddingModelId:
						config.last_embedding_model_id ?? null,
					discordQuickConnect: config.discord_quick_connect,
					discordAutoConversation: config.discord_auto_conversation,
					onichanAutoConversation: config.onichan_auto_conversation,
					quickConfigLoaded: true,
				});
			} catch (error) {
				console.error('Failed to load sidecar quick config:', error);
			}
		},

		// Persist a single config field
		saveQuickConfigField: async (key: string, value: string | null) => {
			try {
				await commands.setSidecarQuickConfigField(key, value);
			} catch (error) {
				console.error('Failed to save sidecar config field:', error);
			}
		},

		setDiscordAutoConversation: async (enabled: boolean) => {
			set({ discordAutoConversation: enabled, discordQuickConnect: enabled });
			const account = signedInId();
			if (enabled && account) setListeningAccount(account);
			try {
				for (const flag of ['discord_auto_conversation', 'discord_quick_connect'])
					await commands.setSidecarQuickConfigFlag(flag, enabled);
			} catch (error) {
				console.error(
					'Failed to save discord auto conversation:',
					error,
				);
			}
		},

		setOnichanAutoConversation: async (enabled: boolean) => {
			set({ onichanAutoConversation: enabled });
			try {
				await commands.setSidecarQuickConfigFlag(
					'onichan_auto_conversation',
					enabled,
				);
			} catch (error) {
				console.error('Failed to save continuous conversation:', error);
			}
		},

		// LLM actions
		loadLlm: async (modelId: string) => {
			set({ llmLoading: true });
			try {
				const result = await commands.loadLocalLlm(modelId);
				if (result.status === 'ok') {
					set({
						llmLoaded: true,
						llmModelName: modelId,
						lastLlmModelId: modelId,
					});
					get().saveQuickConfigField('last_llm_model_id', modelId);
				} else {
					console.error('Failed to load LLM:', result.error);
				}
			} catch (error) {
				console.error('Failed to load LLM:', error);
			} finally {
				set({ llmLoading: false });
			}
		},

		unloadLlm: async () => {
			try {
				await commands.unloadLocalLlm();
				set({ llmLoaded: false, llmModelName: null });
			} catch (error) {
				console.error('Failed to unload LLM:', error);
			}
		},

		setLlmLoading: (loading: boolean) => set({ llmLoading: loading }),

		quickStartLlm: async () => {
			const { lastLlmModelId, loadLlm } = get();
			if (!lastLlmModelId) return;
			await loadLlm(lastLlmModelId);
		},

		// TTS actions
		loadTts: async (modelId: string) => {
			set({ ttsLoading: true });
			try {
				const result = await commands.loadLocalTts(modelId);
				if (result.status === 'ok') {
					set({ ttsLoaded: true, lastTtsModelId: modelId });
					get().saveQuickConfigField('last_tts_model_id', modelId);
				} else {
					console.error('Failed to load TTS:', result.error);
				}
			} catch (error) {
				console.error('Failed to load TTS:', error);
			} finally {
				set({ ttsLoading: false });
			}
		},

		unloadTts: async () => {
			try {
				await commands.unloadLocalTts();
				set({ ttsLoaded: false });
			} catch (error) {
				console.error('Failed to unload TTS:', error);
			}
		},

		setTtsLoading: (loading: boolean) => set({ ttsLoading: loading }),

		quickStartTts: async () => {
			const { lastTtsModelId, loadTts } = get();
			if (!lastTtsModelId) return;
			await loadTts(lastTtsModelId);
		},

		// Discord actions
		updateDiscordState: (state: Partial<DiscordState>) => {
			set({
				discordConnected: state.connected ?? get().discordConnected,
				discordInVoice: state.in_voice ?? get().discordInVoice,
				discordGuild: state.guild_name ?? get().discordGuild,
				discordChannel: state.channel_name ?? get().discordChannel,
			});
		},

		setDiscordConversationRunning: (running: boolean) => {
			set({ discordConversationRunning: running });
		},

		joinDiscord: async (channel) => {
			if (channel) {
				if (
					get().discordInVoice &&
					channel.channelId !== get().lastDiscordChannelId
				) {
					await commands.discordDisconnect();
					set({
						discordConnected: false,
						discordInVoice: false,
						discordConversationRunning: false,
					});
				}
				set({
					lastDiscordGuildId: channel.guildId,
					lastDiscordGuildName: channel.guildName,
					lastDiscordChannelId: channel.channelId,
					lastDiscordChannelName: channel.channelName,
				});
				const save = get().saveQuickConfigField;
				void save('last_discord_guild_id', channel.guildId);
				void save('last_discord_guild_name', channel.guildName);
				void save('last_discord_channel_id', channel.channelId);
				void save('last_discord_channel_name', channel.channelName);
			}
			await get().setDiscordAutoConversation(true);
			await get().quickStartDiscord();
		},

		leaveDiscord: async () => {
			set({ discordLoading: true });
			try {
				await get().setDiscordAutoConversation(false);
				const result = await commands.discordDisconnect();
				set({
					discordProblem:
						result.status === 'error'
							? `Could not leave: ${result.error}`
							: null,
				});
			} catch (error) {
				set({ discordProblem: `Could not leave: ${error}` });
			} finally {
				set({ discordLoading: false });
			}
		},

		quickStartDiscord: async () => {
			const {
				lastDiscordGuildId,
				lastDiscordChannelId,
				discordConnected,
			} = get();
			set({ discordLoading: true, discordProblem: null });
			try {
				// Step 1: Connect bot to Discord gateway if not already connected
				if (!discordConnected) {
					const { error: unavailable } =
						await commands.discordGetStatus();
					if (unavailable) {
						set({ discordProblem: unavailable });
						return;
					}
					const hasToken = await commands.discordHasToken();
					if (!hasToken) {
						set({ discordProblem: 'No Discord bot token is saved.' });
						return;
					}
					const connectResult =
						await commands.discordConnectWithStoredToken();
					if (connectResult.status !== 'ok') {
						set({
							discordProblem: `Could not connect to Discord: ${connectResult.error}`,
						});
						return;
					}
					// Wait briefly for Discord cache to populate
					await new Promise((resolve) => setTimeout(resolve, 2000));
				}

				// Step 2: Join last voice channel if we have saved config
				if (get().discordInVoice) {
					await get().autoListen();
				} else if (lastDiscordGuildId && lastDiscordChannelId) {
					const joinResult = await commands.discordConnect(
						lastDiscordGuildId,
						lastDiscordChannelId,
					);
					if (joinResult.status !== 'ok') {
						set({
							discordProblem: `Could not join the voice channel: ${joinResult.error}`,
						});
					} else {
						set({ discordInVoice: true });
						await get().autoListen();
					}
				}
			} catch (error) {
				set({ discordProblem: `Could not start Discord voice: ${error}` });
			} finally {
				set({ discordLoading: false });
			}
		},

		autoListen: () => {
			const run = async () => {
				const wanted = () =>
					get().discordAutoConversation &&
					get().discordInVoice &&
					!get().discordConversationRunning;
				if (!wanted()) return;
				const account = signedInId();
				if (!account) {
					set({ discordProblem: SIGNED_OUT });
					return;
				}
				if (listeningAccount() !== account) {
					set({ discordProblem: NOT_THIS_ACCOUNT });
					return;
				}
				const result = await startConversation(
					() =>
						set({
							discordLoading: false,
							discordProblem: 'Waiting for a connection to KBVE.',
						}),
					() => wanted() && signedInId() === account,
					account,
				);
				if (result.started)
					set({ discordConversationRunning: true, discordProblem: null });
				else
					set({
						discordProblem:
							result.error ?? (signedInId() ? null : SIGNED_OUT),
					});
			};
			listening = listening.then(run).catch((error) =>
				set({ discordProblem: `Could not start listening: ${error}` }),
			);
			return listening;
		},

		setDiscordProblem: (problem) => set({ discordProblem: problem }),

		setDiscordUnheard: (why) => {
			clearTimeout(unheardTimer);
			set({ discordUnheard: why });
			if (why)
				unheardTimer = setTimeout(
					() => set({ discordUnheard: null }),
					UNHEARD_FOR_MS,
				);
		},

		loadDiscordHearsStaff: async () => {
			set({ discordHearsStaff: await commands.discordHearsStaff() });
		},

		setDiscordHearsStaff: async (enabled) => {
			set({ discordHearsStaff: enabled });
			get().setDiscordUnheard(null);
			try {
				await commands.discordSetHearsStaff(enabled);
			} catch (error) {
				console.error('Failed to save who Amy answers:', error);
				await get().loadDiscordHearsStaff();
			}
		},

		// Onichan actions
		updateOnichanState: (state: Partial<OnichanState>) => {
			set({
				onichanActive: state.active ?? get().onichanActive,
				onichanMode: state.mode ?? get().onichanMode,
				llmLoaded: state.local_llm_loaded ?? get().llmLoaded,
				ttsLoaded: state.local_tts_loaded ?? get().ttsLoaded,
			});
		},

		setOnichanConversationRunning: (running: boolean) => {
			set({ onichanConversationRunning: running });
		},

		// Memory actions
		updateMemoryState: (state: Partial<MemoryState>) => {
			set({
				memoryRunning: state.is_running ?? get().memoryRunning,
				memoryModelLoaded:
					state.model_loaded ?? get().memoryModelLoaded,
				memoryCount: state.total_memories ?? get().memoryCount,
			});
		},

		quickStartMemory: async () => {
			const { lastEmbeddingModelId, saveQuickConfigField } = get();
			const modelId = lastEmbeddingModelId;
			if (!modelId) return;
			set({ memoryLoading: true });
			try {
				const result = await commands.loadEmbeddingModel(modelId);
				if (result.status === 'ok') {
					set({
						memoryRunning: true,
						memoryModelLoaded: true,
						lastEmbeddingModelId: modelId,
					});
					saveQuickConfigField('last_embedding_model_id', modelId);
				} else {
					console.error('Failed to start memory:', result.error);
				}
			} catch (error) {
				console.error('Failed to quick-start memory:', error);
			} finally {
				set({ memoryLoading: false });
			}
		},

		quickStopMemory: async () => {
			set({ memoryLoading: true });
			try {
				await commands.unloadMemoryModel();
				set({ memoryRunning: false, memoryModelLoaded: false });
			} catch (error) {
				console.error('Failed to stop memory:', error);
			} finally {
				set({ memoryLoading: false });
			}
		},
	})),
);

const started = globalThis as { __kbveSidecarStarted?: boolean };

/** Loads saved sidecar settings, listens for engine events and runs quick connect, once
 * per app run (a hot reload does not start it again). */
export const initializeSidecarStore = () => {
	if (started.__kbveSidecarStarted) return;
	started.__kbveSidecarStarted = true;
	void useSidecarStore.getState().initialize();
};

// Hook for cleanup (call on app unmount)
export const cleanupSidecarStore = () => {
	const { cleanup } = useSidecarStore.getState();
	cleanup();
};
