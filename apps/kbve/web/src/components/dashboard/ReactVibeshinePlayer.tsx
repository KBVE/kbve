import { useEffect, useMemo, useRef, useState } from 'react';
import { useStore } from '@nanostores/react';
import {
	$playerState,
	$hostStatus,
	$lastError,
	$controlling,
	$leaveRequest,
	$muted,
	$playRequest,
	$reconnectAttempt,
	$selectedApp,
	$sessions,
	VibeshineSession,
	appNumericId,
	fetchHostStatus,
	playOrMute,
	refreshSessions,
} from './vibeshineService';
import { $streamStats, type StreamStats } from './vibeshineStats';
import { attachInput, keyboardLock } from './vibeshineInput';
import { attachGamepads } from './vibeshineGamepad';
import { VibeshineKeyboard } from './vibeshineKeyboard';
import { DashGateView } from './dashboard-ui';
import {
	$streamSettings,
	BITRATE_OPTIONS_KBPS,
	CODEC_LABEL,
	FPS_OPTIONS,
	RESOLUTIONS,
	browserCodecs,
	resolveCodec,
	toStreamConfig,
	type Codec,
	type CodecChoice,
	type Resolution,
	type StreamSettings,
} from './vibeshineSettings';
import { reconnectLabel } from './vibeshineReconnect';
import {
	cannotPlay,
	joinNotice,
	sharedConfig,
	viewerCount,
	worthJoining,
} from './vibeshineShare';

const ESC_HINT_MS = 3000;
const SESSIONS_POLL_MS = 10_000;

function fmt(v: number | null, digits: number, unit: string): string {
	return v === null ? '–' : `${v.toFixed(digits)}${unit}`;
}

function StatsOverlay({ stats }: { stats: StreamStats | null }) {
	return (
		<div className="vibeshine-player__stats" aria-hidden="true">
			<div>RTT {fmt(stats?.rttMs ?? null, 0, ' ms')}</div>
			<div>
				{fmt(stats?.fps ?? null, 0, ' fps')}
				{stats?.codec ? ` ${stats.codec}` : ''}
			</div>
			<div>
				{fmt(
					stats?.bitrateKbps != null
						? stats.bitrateKbps / 1000
						: null,
					1,
					' Mbps',
				)}
			</div>
			<div>loss {fmt(stats?.packetLossPct ?? null, 1, '%')}</div>
			<div>jitter {fmt(stats?.jitterMs ?? null, 0, ' ms')}</div>
			<div>decode {fmt(stats?.decodeMs ?? null, 1, ' ms')}</div>
			<div>{stats?.pairType ?? '–'}</div>
		</div>
	);
}

function SettingsRow({
	settings,
	codecs,
	disabled,
}: {
	settings: StreamSettings;
	codecs: Codec[];
	disabled: boolean;
}) {
	const set = (patch: Partial<StreamSettings>) =>
		$streamSettings.set({ ...settings, ...patch });
	return (
		<div className="vibeshine-player__settings">
			<label>
				Resolution
				<select
					disabled={disabled}
					value={settings.resolution}
					onChange={(e) =>
						set({ resolution: e.target.value as Resolution })
					}>
					{Object.keys(RESOLUTIONS).map((r) => (
						<option key={r} value={r}>
							{r}
						</option>
					))}
				</select>
			</label>
			<label>
				FPS
				<select
					disabled={disabled}
					value={settings.fps}
					onChange={(e) => set({ fps: Number(e.target.value) })}>
					{FPS_OPTIONS.map((f) => (
						<option key={f} value={f}>
							{f}
						</option>
					))}
				</select>
			</label>
			<label>
				Bitrate
				<select
					disabled={disabled}
					value={settings.bitrateKbps}
					onChange={(e) =>
						set({ bitrateKbps: Number(e.target.value) })
					}>
					{BITRATE_OPTIONS_KBPS.map((b) => (
						<option key={b} value={b}>
							{b / 1000} Mbps
						</option>
					))}
				</select>
			</label>
			<label>
				Codec
				<select
					disabled={disabled}
					value={settings.codec}
					onChange={(e) =>
						set({ codec: e.target.value as CodecChoice })
					}>
					<option value="auto">
						Auto ({CODEC_LABEL[resolveCodec('auto', codecs)]})
					</option>
					{codecs.map((c) => (
						<option key={c} value={c}>
							{CODEC_LABEL[c]}
						</option>
					))}
				</select>
			</label>
		</div>
	);
}

const STATE_LABEL: Record<string, string> = {
	idle: 'Ready',
	checking: 'Checking host…',
	'host-offline': 'Host offline',
	signaling: 'Negotiating session…',
	connecting: 'Connecting media…',
	streaming: 'Streaming',
	ended: 'Stream ended',
	error: 'Could not play',
};

export default function ReactVibeshinePlayer() {
	const state = useStore($playerState);
	const hostStatus = useStore($hostStatus);
	const lastError = useStore($lastError);
	const muted = useStore($muted);
	const controlling = useStore($controlling);
	const sessions = useStore($sessions);
	const selectedApp = useStore($selectedApp);
	const streamStats = useStore($streamStats);
	const reconnectAttempt = useStore($reconnectAttempt);
	const storedSettings = useStore($streamSettings);
	const codecs = useMemo(() => browserCodecs(), []);
	const settings =
		storedSettings.codec === 'auto' || codecs.includes(storedSettings.codec)
			? storedSettings
			: { ...storedSettings, codec: 'auto' as const };
	const [showStats, setShowStats] = useState(false);
	const [showKeyboard, setShowKeyboard] = useState(false);
	const videoRef = useRef<HTMLVideoElement>(null);
	const [session] = useState(() => new VibeshineSession());
	const appId = selectedApp ? appNumericId(selectedApp) : null;
	const playRequest = useStore($playRequest);
	const leaveRequest = useStore($leaveRequest);
	useEffect(() => {
		if (leaveRequest) void session.stop();
	}, [leaveRequest, session]);
	const settingsRef = useRef({ settings, codecs });
	settingsRef.current = { settings, codecs };

	// The apps panel asks for a start; a stream already up is left first, since the host runs one app.
	useEffect(() => {
		if (!playRequest) return;
		const app = $selectedApp.get();
		const id = app ? appNumericId(app) : null;
		const video = videoRef.current;
		if (id === null || !video) return;
		const { settings: s, codecs: c } = settingsRef.current;
		void session.stop(false).then(() =>
			session.start(video, id, toStreamConfig(s, c)),
		);
	}, [playRequest, session]);

	useEffect(() => {
		void fetchHostStatus().catch(() => null);
		const onPageHide = () => session.leave();
		window.addEventListener('pagehide', onPageHide);
		return () => {
			window.removeEventListener('pagehide', onPageHide);
			void session.stop();
		};
	}, [session]);

	const reachable = hostStatus?.reachable === true;
	const settled =
		state === 'streaming' ||
		state === 'idle' ||
		state === 'ended' ||
		state === 'error';
	useEffect(() => {
		if (!reachable || !settled) return;
		const poll = () => {
			if (!document.hidden) void refreshSessions();
		};
		poll();
		const timer = window.setInterval(poll, SESSIONS_POLL_MS);
		document.addEventListener('visibilitychange', poll);
		return () => {
			window.clearInterval(timer);
			document.removeEventListener('visibilitychange', poll);
		};
	}, [reachable, settled, state]);

	const stageRef = useRef<HTMLDivElement>(null);
	useEffect(() => {
		const stage = stageRef.current;
		const video = videoRef.current;
		if (state !== 'streaming' || !controlling || !stage || !video) return;
		stage.focus();
		const stopInput = attachInput(stage, video, session.sendInput);
		const stopPads = attachGamepads(session.sendInput);
		return () => {
			stopPads();
			stopInput();
		};
	}, [state, session, controlling]);

	const gated = state === 'auth-required';
	const [focused, setFocused] = useState(false);
	const [fullscreen, setFullscreen] = useState(false);
	const [escHint, setEscHint] = useState<string | null>(null);
	useEffect(() => {
		const stage = stageRef.current;
		if (!stage) return;
		const onChange = () => {
			const full = document.fullscreenElement === stage;
			setFullscreen(full);
			if (full) stage.focus();
		};
		document.addEventListener('fullscreenchange', onChange);
		return () => {
			document.removeEventListener('fullscreenchange', onChange);
			setFullscreen(false);
		};
	}, [gated]);

	const sendsKeys = state === 'streaming' && controlling;
	useEffect(() => {
		if (!fullscreen) return;
		let over = false;
		let timer = 0;
		const show = (text: string) => {
			if (over) return;
			setEscHint(text);
			timer = window.setTimeout(() => setEscHint(null), ESC_HINT_MS);
		};
		const press = () => show('Press Esc to leave fullscreen');
		const lock = sendsKeys ? keyboardLock(navigator) : null;
		if (lock)
			lock.lock().then(
				() => show('Hold Esc to leave fullscreen'),
				press,
			);
		else press();
		return () => {
			over = true;
			window.clearTimeout(timer);
			setEscHint(null);
			lock?.unlock();
		};
	}, [fullscreen, sendsKeys]);

	useEffect(() => {
		if (
			state !== 'streaming' &&
			state !== 'reconnecting' &&
			document.fullscreenElement === stageRef.current
		)
			void document.exitFullscreen().catch(() => {});
	}, [state]);

	const toggleFullscreen = () => {
		const stage = stageRef.current;
		if (!stage) return;
		if (document.fullscreenElement === stage)
			void document.exitFullscreen().catch(() => {});
		else void stage.requestFullscreen().catch(() => {});
	};

	const busy =
		state === 'checking' || state === 'signaling' || state === 'connecting';
	const streaming = state === 'streaming';
	const reconnecting = state === 'reconnecting';
	const joinable = worthJoining(sessions, codecs);
	const notice =
		streaming || busy || reconnecting ? null : joinNotice(joinable);
	const viewers = viewerCount(sessions);
	const blocked = notice ? cannotPlay(sharedConfig(joinable), codecs) : null;

	if (state === 'auth-required')
		return (
			<DashGateView
				state="unauthenticated"
				noun="remote play"
				title="Sign in to use remote play"
			/>
		);

	return (
		<div className="vibeshine-player">
			<div className="vibeshine-player__screen">
				<div
					ref={stageRef}
					tabIndex={0}
					className="vibeshine-player__stage"
					onFocus={() => setFocused(true)}
					onBlur={(e) =>
						setFocused(
							e.currentTarget.contains(
								e.relatedTarget as Node | null,
							),
						)
					}>
					<video
						ref={videoRef}
						playsInline
						autoPlay
						muted={false}
						className="vibeshine-player__video"
					/>
					{streaming && (!controlling || !focused) && (
						<div className="vibeshine-player__hint">
							{controlling
								? 'Click the picture to control it'
								: 'Watching only'}
						</div>
					)}
					{streaming && showStats && (
						<StatsOverlay stats={streamStats} />
					)}
					{streaming && escHint && (
						<div className="vibeshine-player__hint vibeshine-player__hint--top">
							{escHint}
						</div>
					)}
					{!streaming && (
						<div className="vibeshine-player__overlay">
							<p>
								{reconnecting
									? reconnectLabel(reconnectAttempt)
									: (STATE_LABEL[state] ?? state)}
							</p>
							{state === 'error' && lastError && (
								<p
									className="vibeshine-player__error"
									role="alert">
									{lastError}
								</p>
							)}
							{state === 'ended' && lastError && (
								<p role="status">{lastError}</p>
							)}
							{hostStatus && (
								<p className="vibeshine-player__meta">
									host:{' '}
									{hostStatus.reachable
										? `up (${hostStatus.latency_ms ?? '?'} ms via tunnel)`
										: 'unreachable'}
								</p>
							)}
						</div>
					)}
					{streaming && muted && (
						<button
							type="button"
							className="vibeshine-player__unmute"
							onClick={() => {
								const v = videoRef.current;
								if (!v) return;
								v.muted = false;
								void playOrMute(v);
							}}>
							Sound is off. Turn it on
						</button>
					)}
				</div>
				{streaming && controlling && showKeyboard && (
					<VibeshineKeyboard
						send={session.sendInput}
						onClose={() => setShowKeyboard(false)}
					/>
				)}
			</div>
			<div className="vibeshine-player__controls">
				{!streaming && !reconnecting ? (
					<button
						type="button"
						className="vibeshine-btn--primary"
						disabled={busy || appId === null || blocked !== null}
						onClick={() => {
							if (videoRef.current && appId !== null) {
								void session.start(
									videoRef.current,
									appId,
									toStreamConfig(settings, codecs),
								);
							}
						}}>
						{busy
							? 'Connecting…'
							: appId === null
								? 'Select an app'
								: blocked
									? 'Cannot join'
									: notice
										? 'Join stream'
										: `Play ${String(selectedApp?.name ?? 'app')}`}
					</button>
				) : (
					<button
						type="button"
						className="vibeshine-btn--danger"
						onClick={() => {
							void session.stop();
						}}>
						Disconnect
					</button>
				)}
				{streaming && (
					<button
						type="button"
						onClick={() => $controlling.set(!controlling)}>
						{controlling ? 'Just watch' : 'Take control'}
					</button>
				)}
				{streaming && document.fullscreenEnabled && (
					<button
						type="button"
						aria-pressed={fullscreen}
						onClick={toggleFullscreen}>
						Fullscreen
					</button>
				)}
				{streaming && (
					<button
						type="button"
						aria-pressed={showStats}
						onClick={() => setShowStats((v) => !v)}>
						Stats
					</button>
				)}
				{streaming && controlling && (
					<button
						type="button"
						aria-pressed={showKeyboard}
						onClick={() => setShowKeyboard((v) => !v)}>
						Keyboard
					</button>
				)}
				<button
					type="button"
					className="vibeshine-btn--end"
					disabled={busy || reconnecting}
					onClick={() => {
						void fetchHostStatus().catch(() => null);
					}}>
					Refresh status
				</button>
			</div>
			{streaming && viewers > 1 && (
				<p className="vibeshine-player__meta">
					{viewers} connected, you included. Everyone in control
					shares one mouse and keyboard.
				</p>
			)}
			{blocked ? (
				<p className="vibeshine-player__error">{blocked}</p>
			) : (
				notice && <p className="vibeshine-player__meta">{notice}</p>
			)}
			{!streaming && (
				<SettingsRow
					settings={settings}
					codecs={codecs}
					disabled={busy || reconnecting || notice !== null}
				/>
			)}
		</div>
	);
}
