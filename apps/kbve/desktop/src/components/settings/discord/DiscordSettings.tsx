import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import { commands } from '@/bindings';
import { useSidecarStore, type DiscordChannel } from '@/stores/sidecarStore';
import { SettingsCard } from '../../SettingsCard';
import { VoiceFeed, type FeedMessage } from '../../VoiceFeed';
import { ZonosVoiceCard } from './ZonosVoiceCard';

const FEED_MAX = 100;
const muted = { color: 'var(--color-text-muted)' } as const;

const PHASE: Record<string, string> = {
	transcribing: 'hearing you',
	thinking: 'thinking',
	speaking: 'speaking',
};

/** Amy in Discord: Join or Leave, one box that she says aloud, and the rest under Settings. */
export function DiscordSettings() {
	const { t } = useTranslation();
	const inVoice = useSidecarStore((s) => s.discordInVoice);
	const listening = useSidecarStore((s) => s.discordConversationRunning);
	const loading = useSidecarStore((s) => s.discordLoading);
	const problem = useSidecarStore((s) => s.discordProblem);
	const unheard = useSidecarStore((s) => s.discordUnheard);
	const channelId = useSidecarStore((s) => s.lastDiscordChannelId);
	const channelName = useSidecarStore((s) => s.lastDiscordChannelName);
	const join = useSidecarStore((s) => s.joinDiscord);
	const leave = useSidecarStore((s) => s.leaveDiscord);
	const [hasToken, setHasToken] = useState<boolean | null>(null);
	const [phase, setPhase] = useState('');

	useEffect(() => {
		void commands.discordHasToken().then(setHasToken);
		const off = listen<string>('discord-conversation-state', (e) =>
			setPhase(e.payload),
		);
		return () => void off.then((fn) => fn());
	}, []);

	const channel = channelName ?? 'the voice channel';
	const ready = hasToken && channelId;
	const setup = hasToken === false || (hasToken && !channelId);
	const line = loading
		? inVoice
			? `In ${channel}…`
			: `Joining ${channel}…`
		: !inVoice
			? 'Not in Discord'
			: listening
				? `In ${channel}, ${PHASE[phase] ?? 'listening'}`
				: `In ${channel}, but she cannot hear anyone`;

	return (
		<div className="flex flex-col gap-6">
			<SettingsCard title="Amy in Discord">
				<div className="flex flex-col gap-4 px-5 py-4">
					<div className="flex items-center gap-3">
						<span
							className="h-2 w-2 rounded-full"
							style={{
								backgroundColor:
									inVoice && listening
										? 'var(--color-toggle-on)'
										: 'var(--color-border)',
							}}
						/>
						<span className="text-body mr-auto">{line}</span>
						{inVoice && !listening && !loading && (
							<button className="ui-btn" onClick={() => void join()}>
								Try again
							</button>
						)}
						{inVoice ? (
							<button
								className="ui-btn"
								disabled={loading}
								onClick={() => void leave()}>
								Leave
							</button>
						) : (
							<button
								className="ui-btn ui-btn--primary"
								disabled={loading || !ready}
								onClick={() => void join()}>
								Join
							</button>
						)}
					</div>

					{setup && (
						<p className="text-caption" style={muted}>
							{hasToken
								? 'Choose a voice channel under Settings first.'
								: 'Add the bot token under Settings first.'}
						</p>
					)}
					{problem && !listening && (
						<div role="alert" className="alert-danger text-caption">
							{problem}
						</div>
					)}
					{listening && unheard && (
						<p role="status" className="text-caption" style={muted}>
							{t(`discord.conversation.unheard.${unheard}`)}
						</p>
					)}

					<DiscordFeed />
					<SayBox inVoice={inVoice} />
				</div>
			</SettingsCard>

			<details open={setup || undefined}>
				<summary className="text-body cursor-pointer px-1">Settings</summary>
				<div className="mt-4 flex flex-col gap-6">
					{hasToken && <ChannelPicker join={join} />}
					<StaffSetting />
					{hasToken && <ZonosVoiceCard />}
					{hasToken !== null && (
						<TokenSetting saved={hasToken} onChange={setHasToken} />
					)}
				</div>
			</details>
		</div>
	);
}

function SayBox({ inVoice }: { inVoice: boolean }) {
	const [text, setText] = useState('');
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);

	const say = async () => {
		if (!text.trim() || busy) return;
		setBusy(true);
		setError(null);
		try {
			const res = await commands.sayInDiscord(text.trim());
			if (res.status === 'ok') setText('');
			else setError(res.error);
		} catch (e) {
			setError(String(e));
		} finally {
			setBusy(false);
		}
	};

	return (
		<div className="flex flex-col gap-2">
			<div className="flex gap-2">
				<input
					className="ui-control flex-1"
					aria-label="What Amy says"
					value={text}
					disabled={!inVoice}
					placeholder={
						inVoice
							? 'Type what Amy should say'
							: 'Join first, then type what Amy should say'
					}
					onChange={(e) => setText(e.target.value)}
					onKeyDown={(e) => {
						if (e.key === 'Enter' && !e.nativeEvent.isComposing) void say();
					}}
				/>
				<button
					className="ui-btn"
					disabled={!inVoice || busy || !text.trim()}
					onClick={() => void say()}>
					{busy ? 'Saying…' : 'Say'}
				</button>
			</div>
			{error && (
				<div role="alert" className="alert-danger text-caption">
					Not said: {error}
				</div>
			)}
		</div>
	);
}

function DiscordFeed() {
	const [feed, setFeed] = useState<FeedMessage[]>([]);

	useEffect(() => {
		const add = (m: FeedMessage) =>
			setFeed((prev) => [...prev, m].slice(-FEED_MAX));
		const offs = [
			listen<{
				user_id: string;
				text: string;
				skipped: boolean;
				why?: string;
			}>('discord-user-speech', ({ payload }) =>
				add({
					role: 'user',
					content: payload.text,
					speaker: `Discord ${payload.user_id.slice(-4)}`,
					skipped: payload.skipped,
					why: payload.why,
				}),
			),
			listen<{ kind: string; text: string }>(
				'discord-bot-speech',
				({ payload }) =>
					add({
						role: 'assistant',
						content: payload.text,
						kind: payload.kind,
					}),
			),
			listen('discord-bot-interrupted', () =>
				setFeed((prev) => {
					const last = prev.map((m) => m.role).lastIndexOf('assistant');
					return prev.map((m, i) => (i === last ? { ...m, cut: true } : m));
				}),
			),
		];
		return () => offs.forEach((off) => void off.then((fn) => fn()));
	}, []);

	return <VoiceFeed feed={feed} empty="What you and Amy say shows up here." />;
}

function ChannelPicker({
	join,
}: {
	join: (channel: DiscordChannel) => Promise<void>;
}) {
	const saved = useSidecarStore((s) => s.lastDiscordChannelId);
	const name = useSidecarStore((s) => s.lastDiscordChannelName);
	const [channels, setChannels] = useState<DiscordChannel[] | null>(null);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);

	const load = async () => {
		setBusy(true);
		setError(null);
		try {
			setChannels(await voiceChannels());
		} catch (e) {
			setError(e instanceof Error ? e.message : String(e));
		} finally {
			setBusy(false);
		}
	};

	return (
		<SettingsCard title="Voice channel">
			<div className="flex flex-col gap-2 px-5 py-4">
				{channels ? (
					<select
						className="ui-control"
						aria-label="Voice channel"
						value={saved ?? ''}
						onChange={(e) => {
							const to = channels.find((c) => c.channelId === e.target.value);
							if (to) void join(to);
						}}>
						<option value="" disabled>
							Choose where Amy joins
						</option>
						{channels.map((c) => (
							<option key={c.channelId} value={c.channelId}>
								{c.guildName} / {c.channelName}
							</option>
						))}
					</select>
				) : (
					<div className="flex items-center justify-between gap-6">
						<span className="text-body">{name ?? 'None chosen yet'}</span>
						<button
							className="ui-btn"
							disabled={busy}
							onClick={() => void load()}>
							{busy ? 'Looking…' : 'Change'}
						</button>
					</div>
				)}
				{error && (
					<div role="alert" className="alert-danger text-caption">
						{error}
					</div>
				)}
			</div>
		</SettingsCard>
	);
}

const GUILD_TRIES = 5;

/** Every voice channel the bot can see. Discord fills the server list a moment after connecting. */
async function voiceChannels(): Promise<DiscordChannel[]> {
	const status = await commands.discordGetStatus();
	if (!status.connected) {
		const res = await commands.discordConnectWithStoredToken();
		if (res.status === 'error') throw new Error(res.error);
	}
	for (let i = 0; i < GUILD_TRIES; i++) {
		const guilds = await commands.discordGetGuilds();
		if (guilds.status === 'error') throw new Error(guilds.error);
		if (guilds.data.length > 0) {
			const lists = await Promise.all(
				guilds.data.map(async (g) => {
					const res = await commands.discordGetChannels(g.id);
					return res.status === 'ok'
						? res.data.map((c) => ({
								guildId: g.id,
								guildName: g.name,
								channelId: c.id,
								channelName: c.name,
							}))
						: [];
				}),
			);
			return lists.flat();
		}
		await new Promise((resolve) => setTimeout(resolve, 1000));
	}
	throw new Error('The bot is not in any Discord server yet.');
}

function StaffSetting() {
	const { t } = useTranslation();
	const on = useSidecarStore((s) => s.discordHearsStaff);
	const load = useSidecarStore((s) => s.loadDiscordHearsStaff);
	const save = useSidecarStore((s) => s.setDiscordHearsStaff);
	useEffect(() => void load(), [load]);
	return (
		<label className="flex cursor-pointer items-start gap-3 px-1">
			<input
				type="checkbox"
				className="mt-1"
				checked={on}
				onChange={(e) => void save(e.target.checked)}
			/>
			<span className="flex flex-col gap-1">
				<span className="text-body">
					{t('discord.conversation.staff.label')}
				</span>
				<span className="text-caption" style={muted}>
					{t('discord.conversation.staff.description')}
				</span>
			</span>
		</label>
	);
}

function TokenSetting({
	saved,
	onChange,
}: {
	saved: boolean;
	onChange: (saved: boolean) => void;
}) {
	const [token, setToken] = useState('');
	const [error, setError] = useState<string | null>(null);

	const save = async () => {
		const res = await commands.discordSetToken(token.trim());
		if (res.status === 'error') return setError(res.error);
		setToken('');
		setError(null);
		onChange(true);
	};
	const remove = async () => {
		const res = await commands.discordClearToken();
		if (res.status === 'error') return setError(res.error);
		setError(null);
		onChange(false);
	};

	return (
		<SettingsCard title="Bot token">
			<div className="flex flex-col gap-2 px-5 py-4">
				{saved ? (
					<div className="flex items-center justify-between gap-6">
						<span className="text-body">Saved</span>
						<button
							className="ui-btn ui-btn--danger"
							onClick={() => void remove()}>
							Remove
						</button>
					</div>
				) : (
					<div className="flex gap-2">
						<input
							type="password"
							className="ui-control flex-1"
							aria-label="Bot token"
							placeholder="From the Discord Developer Portal"
							autoComplete="off"
							spellCheck={false}
							value={token}
							onChange={(e) => setToken(e.target.value)}
						/>
						<button
							className="ui-btn"
							disabled={!token.trim()}
							onClick={() => void save()}>
							Save
						</button>
					</div>
				)}
				{error && (
					<div role="alert" className="alert-danger text-caption">
						{error}
					</div>
				)}
			</div>
		</SettingsCard>
	);
}
