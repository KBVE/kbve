import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { SettingsCard } from '../components/SettingsCard';
import { SettingsRow } from '../components/SettingsRow';
import { ToggleSwitch } from '../components/ToggleSwitch';
import { commands } from '../bindings';
import { useAppStore } from '../stores/app';
import { useSidecarStore } from '../stores/sidecarStore';
import { VoiceFeed, type FeedMessage } from '../components/VoiceFeed';

const muted = { color: 'var(--color-text-muted)' } as const;

export function OnichanSettings() {
	const conversing = useSidecarStore((s) => s.onichanConversationRunning);
	const setConversing = useSidecarStore(
		(s) => s.setOnichanConversationRunning,
	);
	const [conversationPhase, setConversationPhase] =
		useState<string>('stopped');
	const [transcript, setTranscript] = useState<FeedMessage[]>([]);
	const [draft, setDraft] = useState('');
	const [chat, setChat] = useState('');
	const [error, setError] = useState<string | null>(null);
	const busyRef = useRef(false);
	const llmLoaded = useSidecarStore((s) => s.llmLoaded);
	const ttsLoaded = useSidecarStore((s) => s.ttsLoaded);
	const setActiveView = useAppStore((s) => s.setActiveView);
	const setOnichanAutoConversation = useSidecarStore(
		(s) => s.setOnichanAutoConversation,
	);

	const refresh = useCallback(async () => {
		setConversing(await commands.onichanIsConversationRunning());
		setTranscript(await commands.onichanGetHistory());
	}, []);

	useEffect(() => {
		void (async () => {
			await refresh();
		})();
	}, [refresh]);

	useEffect(() => {
		const token = listen<{ text: string }>('onichan-token', (e) =>
			setDraft((prev) => prev + e.payload.text),
		);
		const resp = listen<{ text: string }>('onichan-response', (e) => {
			setDraft('');
			setTranscript((prev) => [
				...prev,
				{ role: 'assistant', content: e.payload.text },
			]);
		});
		const speech = listen<string>('onichan-user-speech', (e) => {
			setDraft('');
			setTranscript((prev) => [
				...prev,
				{ role: 'user', content: e.payload },
			]);
		});
		const phase = listen<string>('onichan-conversation-state', (e) =>
			setConversationPhase(e.payload),
		);
		return () => {
			token.then((f) => f());
			resp.then((f) => f());
			speech.then((f) => f());
			phase.then((f) => f());
		};
	}, []);

	const send = async () => {
		if (!chat.trim() || busyRef.current) return;
		busyRef.current = true;
		setError(null);
		setTranscript((prev) => [...prev, { role: 'user', content: chat }]);
		const res = await commands.onichanProcessInput(chat);
		if (res.status === 'ok') {
			if (ttsLoaded) commands.onichanSpeak(res.data);
		} else {
			setDraft('');
			setError(res.error);
		}
		setChat('');
		busyRef.current = false;
	};

	const feed: FeedMessage[] = draft
		? [...transcript, { role: 'assistant', content: draft }]
		: transcript;

	return (
		<>
			{error && <div className="alert-danger text-caption">{error}</div>}

			<SettingsCard title="Assistant on this Mac">
				<SettingsRow
					label="Continuous conversation"
					description="Hands-free, on this Mac's microphone and speakers. Nothing here is heard in Discord">
					<ToggleSwitch
						checked={conversing}
						onChange={async (v) => {
							if (v) {
								const r =
									await commands.onichanStartConversation();
								if (r.status === 'error') {
									setError(r.error);
									return;
								}
							} else await commands.onichanStopConversation();
							setConversing(
								await commands.onichanIsConversationRunning(),
							);
							void setOnichanAutoConversation(v);
						}}
					/>
				</SettingsRow>
				<SettingsRow
					label="Models"
					description={`LLM ${llmLoaded ? 'loaded' : 'not loaded'} · TTS ${
						ttsLoaded ? 'loaded' : 'not loaded'
					} — download and load in the Models view`}>
					<button
						onClick={() => setActiveView('models')}
						className="ui-btn">
						Manage models
					</button>
				</SettingsRow>
			</SettingsCard>

			<SettingsCard title="Conversation">
				<div className="flex flex-col gap-3 px-5 py-4">
					<div className="flex items-center gap-2">
						<span
							className="h-2 w-2 rounded-full"
							style={{
								backgroundColor: conversing
									? 'var(--color-toggle-on)'
									: 'var(--color-border)',
							}}
						/>
						<span className="text-caption" style={muted}>
							{conversing
								? `Conversation mode: ${conversationPhase}`
								: 'Conversation mode off — toggle above for hands-free voice'}
						</span>
					</div>

					<VoiceFeed
						feed={feed}
						empty="Nothing yet. Speak or type below and the exchange shows up here."
					/>

					<div className="flex gap-2">
						<input
							value={chat}
							onChange={(e) => setChat(e.target.value)}
							onKeyDown={(e) => e.key === 'Enter' && send()}
							placeholder={
								llmLoaded
									? 'Type a message…'
									: 'Load a language model first'
							}
							disabled={!llmLoaded}
							className="ui-control flex-1"
						/>
						<button
							onClick={send}
							disabled={!llmLoaded}
							className="ui-btn">
							Send
						</button>
					</div>
				</div>
			</SettingsCard>
		</>
	);
}
