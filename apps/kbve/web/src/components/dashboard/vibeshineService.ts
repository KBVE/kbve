import { atom } from 'nanostores';
import { initSupa, getSupa } from '@/lib/supa';
import {
	UpstreamProbeSchema,
	type UpstreamProbe,
} from '@kbve/proto/platform-schema';
import { MachineListSchema } from '@kbve/proto/vm-schema';
import { $streamStats, startStatsSampler } from './vibeshineStats';
import { handleHostMessage } from './vibeshineGamepad';
import {
	cannotPlay,
	sessionBody,
	sharedConfig,
	worthJoining,
	type HostSession,
} from './vibeshineShare';
import {
	browserCodecs,
	codecsAfter,
	passOver,
	resolveCodec,
} from './vibeshineSettings';
import {
	ApiError,
	codecRefused,
	OFFLINE_ERROR,
	SLOW_ERROR,
	explain,
	nothingRunning,
	wantsFreshTry,
} from './vibeshineRefusal';
import {
	APP_CLOSED_MESSAGE,
	APP_WATCH_MS,
	DISCONNECT_GRACE_MS,
	frameWatch,
	judgeAppStatus,
	judgeConnectionState,
	nextReconnectDelay,
	SETTLED_MS,
	STREAM_FROZEN_MESSAGE,
	type StreamDrop,
} from './vibeshineReconnect';

export type PlayerState =
	| 'idle'
	| 'auth-required'
	| 'checking'
	| 'host-offline'
	| 'signaling'
	| 'connecting'
	| 'streaming'
	| 'reconnecting'
	| 'ended'
	| 'error';

export type HostStatus = UpstreamProbe;

export const $playerState = atom<PlayerState>('idle');
export const $hostStatus = atom<HostStatus | null>(null);
/** Why the stream failed or ended, for the `error` and `ended` states. */
export const $lastError = atom<string | null>(null);
export const $muted = atom(false);
export const $reconnectAttempt = atom(0);
/** Whether this viewer's mouse, keyboard and pads reach the host; joiners start by watching. */
export const $controlling = atom(true);
/** Streams open on the host, ours included; null while unknown. */
export const $sessions = atom<HostSession[] | null>(null);

/** Video and audio can arrive as separate streams; one stream holds every track. */
export function attachTrack(
	video: HTMLVideoElement,
	track: MediaStreamTrack,
): void {
	let stream = video.srcObject;
	if (!(stream instanceof MediaStream)) {
		stream = new MediaStream();
		video.srcObject = stream;
	}
	if (!stream.getTracks().includes(track)) stream.addTrack(track);
}

/** Asks the receiver to play out as soon as it can, trading smoothness for latency. */
export function minimizePlayoutDelay(receiver: RTCRtpReceiver): void {
	const r = receiver as unknown as Record<string, unknown>;
	try {
		if ('jitterBufferTarget' in r) r.jitterBufferTarget = 0;
		else if ('playoutDelayHint' in r) r.playoutDelayHint = 0;
	} catch (e) {
		console.warn('[vibeshine] playout delay not set:', e);
	}
}

/** The click that started the stream may have expired by the time media arrives; play muted then. */
export async function playOrMute(video: HTMLVideoElement): Promise<void> {
	try {
		await video.play();
		$muted.set(video.muted);
	} catch (e) {
		console.warn('[vibeshine] play blocked, retrying muted:', e);
		video.muted = true;
		$muted.set(true);
		await video.play().catch((e2) => {
			console.warn('[vibeshine] muted play failed:', e2);
		});
	}
}

/** True for an ICE candidate on the WireGuard net (10.10.0.0/16); media never rides it. */
export function isWireguardCandidate(candidateLine: string): boolean {
	const body = candidateLine.trim().replace(/^a=/, '');
	if (!body.startsWith('candidate:')) return false;
	const address = body.split(/\s+/)[4] ?? '';
	const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(address);
	return !!m && m[1] === '10' && m[2] === '10';
}

export function stripWireguardCandidates(sdp: string): string {
	return sdp
		.split(/(?<=\n)/)
		.filter((line) => !isWireguardCandidate(line))
		.join('');
}

/** Below this the picture is mush; a link that cannot hold it loses frames instead of detail. */
export const BITRATE_FLOOR_KBPS = 2000;
export const BITRATE_START_KBPS = 8000;
const NOT_MEDIA = /^(rtx|red|ulpfec|flexfec-03)$/i;

/**
 * The host's libwebrtc sender reads its bitrate bounds from the offer: without them it starts
 * near nothing and never passes 2.5 Mbps. Only the copy sent to the host carries them.
 */
export function withBitrateHints(sdp: string, maxKbps: number): string {
	const min = Math.min(BITRATE_FLOOR_KBPS, maxKbps);
	const start = Math.min(BITRATE_START_KBPS, maxKbps);
	const hint = `x-google-min-bitrate=${min};x-google-start-bitrate=${start};x-google-max-bitrate=${maxKbps}`;
	const eol = sdp.includes('\r\n') ? '\r\n' : '\n';
	const lines = sdp.split(eol);

	const media = new Set<string>();
	const hasFmtp = new Set<string>();
	let video = false;
	for (const line of lines) {
		if (line.startsWith('m=')) video = line.startsWith('m=video');
		if (!video) continue;
		const rtpmap = /^a=rtpmap:(\d+) ([^/]+)/.exec(line);
		if (rtpmap && !NOT_MEDIA.test(rtpmap[2])) media.add(rtpmap[1]);
		const fmtp = /^a=fmtp:(\d+) /.exec(line);
		if (fmtp) hasFmtp.add(fmtp[1]);
	}

	const out: string[] = [];
	let needBandwidth = false;
	video = false;
	for (const line of lines) {
		if (line.startsWith('m=')) {
			video = line.startsWith('m=video');
			needBandwidth = video;
			out.push(line);
			continue;
		}
		if (!video) {
			out.push(line);
			continue;
		}
		if (/^b=(AS|TIAS):/.test(line)) continue;
		if (needBandwidth && line.startsWith('a=')) {
			out.push(`b=AS:${maxKbps}`);
			needBandwidth = false;
		}
		const fmtp = /^a=fmtp:(\d+) /.exec(line);
		const rtpmap = /^a=rtpmap:(\d+) /.exec(line);
		if (fmtp && media.has(fmtp[1])) {
			out.push(`${line};${hint}`);
		} else if (rtpmap && media.has(rtpmap[1]) && !hasFmtp.has(rtpmap[1])) {
			out.push(line, `a=fmtp:${rtpmap[1]} ${hint}`);
		} else {
			out.push(line);
		}
		if (needBandwidth && line.startsWith('c=')) {
			out.push(`b=AS:${maxKbps}`);
			needBandwidth = false;
		}
	}
	return out.join(eol);
}

export const STREAM_LOST_ERROR = 'The stream dropped and could not be resumed.';

export const APP_CLOSED =
	'The app was closed on the host, so the stream ended. Press Play to start it again.';
export const NOTHING_RUNNING =
	'Nothing is running on the host any more, so the stream ended. Press Play to start again.';
export const YOU_CLOSED =
	'You closed the app for everyone, so the stream ended.';
export const LEFT_PAGE =
	'The stream ended when you left this page. Press Play to come back.';

export const NO_DIRECT_PATH_ERROR =
	'No direct path to the host from this network. No relay is used, so play stays low-latency.';

const CONNECT_TIMEOUT_MS = 10_000;

const STATUS_URL = '/api/v1/vibeshine/status';
const WEBRTC_BASE = '/api/v1/vibeshine/webrtc';

// Browser-side STUN only; the host returns empty ice_servers (no STUN/TURN
// support) and relies on host candidates + peer-reflexive discovery.
const ICE_SERVERS: RTCIceServer[] = [{ urls: 'stun:stun.l.google.com:19302' }];

const ANSWER_POLL_MS = 1000;
const ANSWER_POLL_LIMIT = 30;

export const ICE_REFETCH_MS = 1000;
export const FRESH_TRY_MS = 3000;

export const READ_TIMEOUT_MS = 15_000;
// The proxy waits 60s at most for the host.
const WRITE_TIMEOUT_MS = 75_000;

// `leave` runs as the page goes and cannot wait for a session lookup.
let lastHeaders: Record<string, string> | null = null;

async function getAuthHeaders(): Promise<Record<string, string> | null> {
	lastHeaders = await readAuthHeaders();
	return lastHeaders;
}

async function readAuthHeaders(): Promise<Record<string, string> | null> {
	const supa = getSupa() ?? initSupa();
	if (!supa) return null;
	const { session } = await supa.getSession();
	if (!session?.access_token) return null;
	return {
		Authorization: `Bearer ${session.access_token}`,
		'Content-Type': 'application/json',
	};
}

async function api<T>(
	path: string,
	init?: { method?: string; body?: unknown; keepalive?: boolean },
): Promise<T> {
	const headers = await getAuthHeaders();
	if (!headers) {
		$playerState.set('auth-required');
		throw new Error('not authenticated');
	}
	const resp = await fetch(`${WEBRTC_BASE}${path}`, {
		method: init?.method ?? 'GET',
		headers,
		body: init?.body !== undefined ? JSON.stringify(init.body) : undefined,
		keepalive: init?.keepalive,
		signal: AbortSignal.timeout(
			init?.method ? WRITE_TIMEOUT_MS : READ_TIMEOUT_MS,
		),
	}).catch((e) => {
		throw new Error(
			e?.name === 'TimeoutError' ? SLOW_ERROR : OFFLINE_ERROR,
		);
	});
	if (!resp.ok) {
		const reason = await resp
			.json()
			.then((b) => (typeof b?.error === 'string' ? b.error : null))
			.catch(() => null);
		throw new ApiError(
			resp.status,
			reason ??
				`${init?.method ?? 'GET'} ${path} → HTTP ${resp.status}`,
		);
	}
	const text = await resp.text();
	return (text ? JSON.parse(text) : {}) as T;
}

export async function fetchHostStatus(): Promise<HostStatus | null> {
	const headers = await getAuthHeaders();
	if (!headers) {
		$playerState.set('auth-required');
		return null;
	}
	const resp = await fetch(STATUS_URL, {
		headers,
		signal: AbortSignal.timeout(READ_TIMEOUT_MS),
	});
	if (!resp.ok) {
		$hostStatus.set({ reachable: false, error: `HTTP ${resp.status}` });
		return null;
	}
	const status = UpstreamProbeSchema.parse(await resp.json());
	$hostStatus.set(status);
	return status;
}

export interface StreamConfig {
	width: number;
	height: number;
	fps: number;
	bitrateKbps: number;
	codec: 'h264' | 'hevc' | 'av1';
	/** Tried in order when the host cannot encode `codec`; absent when the viewer chose it. */
	fallback?: readonly StreamConfig['codec'][];
}

export const DEFAULT_STREAM_CONFIG: StreamConfig = {
	width: 1920,
	height: 1080,
	fps: 60,
	bitrateKbps: 20000,
	codec: 'h264',
};

interface SessionInfo {
	id?: string;
	[key: string]: unknown;
}

interface CreateSessionResponse {
	status?: boolean;
	ice_servers?: RTCIceServer[];
	cert_fingerprint?: string;
	session?: SessionInfo;
	[key: string]: unknown;
}

interface SessionListResponse {
	sessions?: HostSession[];
	[key: string]: unknown;
}

interface SdpResponse {
	sdp?: string;
	type?: string;
	[key: string]: unknown;
}

interface IceCandidatePayload {
	candidate?: string;
	sdpMid?: string | null;
	sdpMLineIndex?: number | null;
}

/** Re-reads who is connected; runs during a stream, so a missing sign-in is left for the next action. */
export async function refreshSessions(): Promise<void> {
	if (!(await getAuthHeaders().catch(() => null))) return;
	const [list] = await Promise.all([
		api<SessionListResponse>('/sessions').catch(() => null),
		fetchSessionStatus(),
	]);
	$sessions.set(list ? (list.sessions ?? []) : null);
	if (!list) await fetchHostStatus().catch(() => null);
}

const OPEN_TRIES = 3;

/** Joins the running stream, or starts one; 'resume' needs an app still running, and null launches nothing. Other viewers' sessions are left alone. Null once `current` is false. */
export async function openSession(
	want: number | 'resume' | null,
	config: StreamConfig,
	current: () => boolean,
): Promise<{
	created: CreateSessionResponse;
	shared: boolean;
	named: boolean;
	codec: StreamConfig['codec'];
} | null> {
	const resume = want === 'resume';
	const appId = resume ? null : want;
	let joinTried = false;
	let asked = config;
	for (let attempt = 1; ; attempt++) {
		const list = await api<SessionListResponse>('/sessions').catch(
			() => null,
		);
		if (!current()) return null;
		const codecs = browserCodecs();
		const running = sharedConfig(worthJoining(list?.sessions, codecs));
		const blocked = cannotPlay(running, codecs);
		if (blocked) throw new Error(blocked);
		// The app is named only once joining without it was refused, as when it has exited under its stream.
		const app = running && !joinTried ? null : appId;
		if (running) joinTried = true;
		try {
			const created = await api<CreateSessionResponse>('/sessions', {
				method: 'POST',
				body: sessionBody(running ?? asked, app, resume),
			});
			return {
				created,
				shared: running !== null,
				named: app !== null,
				codec: (running ?? asked).codec,
			};
		} catch (e) {
			const refused = e instanceof ApiError && e.status === 400;
			if (resume && nothingRunning(e)) throw e;
			const [codec, ...fallback] = asked.fallback ?? [];
			if (!running && codec && codecRefused(e)) {
				if (!current()) return null;
				asked = { ...asked, codec, fallback };
				attempt--;
				continue;
			}
			if (!refused || attempt >= OPEN_TRIES) throw e;
			if (!current()) return null;
		}
	}
}

const ACTIVE: readonly PlayerState[] = [
	'checking',
	'signaling',
	'connecting',
	'streaming',
	'reconnecting',
];

/** The page's own stream, for controls outside the player. */
let playing: VibeshineSession | null = null;

export class VibeshineSession {
	private pc: RTCPeerConnection | null = null;
	private sessionId: string | null = null;
	private iceAbort: AbortController | null = null;
	private input: RTCDataChannel | null = null;
	private connectTimer: ReturnType<typeof setTimeout> | null = null;
	private stopSampler: (() => void) | null = null;
	private target: {
		video: HTMLVideoElement;
		appId: number;
		config: StreamConfig;
	} | null = null;
	private wasConnected = false;
	private triedAfresh = false;
	/** A session was created, so the app was started once and a later try only resumes it. */
	private opened = false;
	/** Whether this stream had an app under it, or only the desktop; null while unknown. */
	private hadApp: boolean | null = null;
	/** Retries since the picture last held for SETTLED_MS; connecting alone does not clear it. */
	private attempts = 0;
	private codec: StreamConfig['codec'] | null = null;
	private retryTimer: ReturnType<typeof setTimeout> | null = null;
	private graceTimer: ReturnType<typeof setTimeout> | null = null;
	private appWatch: ReturnType<typeof setInterval> | null = null;
	private sawApp = false;
	private gen = 0;

	/** Sends to the host's `input` channel; dropped until it is open. */
	sendInput = (data: string | ArrayBuffer): void => {
		if (this.input?.readyState !== 'open') return;
		if (typeof data === 'string') this.input.send(data);
		else this.input.send(data);
	};

	async start(
		video: HTMLVideoElement,
		appId: number,
		config: StreamConfig = DEFAULT_STREAM_CONFIG,
	): Promise<void> {
		this.cancelRetry();
		this.wasConnected = false;
		this.sawApp = false;
		this.triedAfresh = false;
		this.opened = false;
		this.hadApp = null;
		this.target = { video, appId, config };
		playing = this;
		await this.connect();
	}

	/** While retrying, the label stays on the reconnect count. */
	private phase(state: PlayerState): void {
		$playerState.set(this.attempts > 0 ? 'reconnecting' : state);
	}

	private async connect(): Promise<void> {
		const target = this.target;
		if (!target) return;
		const { video, appId, config } = target;
		const gen = ++this.gen;
		$lastError.set(null);
		this.phase('checking');

		const status = await fetchHostStatus().catch(() => null);
		if (gen !== this.gen || $playerState.get() === 'auth-required') return;
		if (!status?.reachable) {
			if (this.attempts > 0) this.fail('Host offline');
			else $playerState.set('host-offline');
			return;
		}

		this.phase('signaling');
		try {
			// A reconnect resumes, so an app closed for everyone is not relaunched.
			const again = this.hadApp === false ? null : 'resume';
			const opened = await openSession(
				this.wasConnected || this.opened ? again : appId,
				config,
				() => gen === this.gen,
			);
			if (!opened) return;
			const { created, shared, named, codec } = opened;
			if (named) this.hadApp = true;
			const createdId = created.session?.id ?? null;
			if (gen !== this.gen) {
				if (createdId) {
					void api(`/sessions/${createdId}`, {
						method: 'DELETE',
					}).catch(() => undefined);
				}
				return;
			}
			this.sessionId = createdId;
			this.codec = codec;
			this.opened = true;
			// A reconnect may find its own dying session, which says nothing about company.
			if (!this.wasConnected) $controlling.set(!shared);
			if (!this.sessionId) {
				throw new Error('session create returned no id');
			}

			const iceServers = created.ice_servers?.length
				? [...created.ice_servers, ...ICE_SERVERS]
				: ICE_SERVERS;

			video.srcObject = null;
			const pc = new RTCPeerConnection({ iceServers });
			this.pc = pc;

			pc.addTransceiver('video', { direction: 'recvonly' });
			pc.addTransceiver('audio', { direction: 'recvonly' });
			// Unreliable but ordered: a late move is worth less than the next one.
			this.input = pc.createDataChannel('input', {
				ordered: true,
				maxRetransmits: 0,
			});
			this.input.binaryType = 'arraybuffer';
			this.input.onmessage = (ev) =>
				handleHostMessage(ev.data as string | ArrayBuffer);

			pc.ontrack = (ev) => {
				minimizePlayoutDelay(ev.receiver);
				attachTrack(video, ev.track);
				void playOrMute(video);
			};

			pc.onicecandidate = (ev) => {
				if (!ev.candidate || !this.sessionId) return;
				const c = ev.candidate;
				void api(`/sessions/${this.sessionId}/ice`, {
					method: 'POST',
					body: {
						candidates: [
							{
								candidate: c.candidate,
								sdpMid: c.sdpMid,
								sdpMLineIndex: c.sdpMLineIndex,
							},
						],
					},
				}).catch((e) =>
					console.warn('[vibeshine] ice send failed:', e),
				);
			};

			pc.onconnectionstatechange = () => {
				if (this.pc !== pc) return;
				switch (
					judgeConnectionState(pc.connectionState, this.wasConnected)
				) {
					case 'connected':
						this.clearConnectTimer();
						this.clearGrace();
						this.wasConnected = true;
						this.startStats(pc);
						this.watchApp();
						$playerState.set('streaming');
						void this.noteApp(pc);
						break;
					case 'grace':
						if (this.graceTimer) break;
						this.graceTimer = setTimeout(() => {
							this.graceTimer = null;
							if (
								this.pc === pc &&
								pc.connectionState === 'disconnected'
							)
								this.lost('disconnected', STREAM_LOST_ERROR);
						}, DISCONNECT_GRACE_MS);
						break;
					case 'drop':
						this.lost('failed', STREAM_LOST_ERROR);
						break;
					case 'no-direct-path':
						this.fail(NO_DIRECT_PATH_ERROR);
						break;
				}
			};

			const offer = await pc.createOffer();
			await pc.setLocalDescription(offer);

			let answer = await api<SdpResponse>(
				`/sessions/${this.sessionId}/offer`,
				{
					method: 'POST',
					body: {
						type: 'offer',
						sdp: withBitrateHints(offer.sdp ?? '', config.bitrateKbps),
					},
				},
			);
			for (let i = 0; !answer.sdp && i < ANSWER_POLL_LIMIT; i++) {
				await new Promise((r) => setTimeout(r, ANSWER_POLL_MS));
				answer = await api<SdpResponse>(
					`/sessions/${this.sessionId}/answer`,
				);
			}
			if (gen !== this.gen) return;
			if (!answer.sdp) {
				throw new Error('no answer SDP from host');
			}
			await pc.setRemoteDescription({
				type: (answer.type as RTCSdpType) ?? 'answer',
				sdp: stripWireguardCandidates(answer.sdp),
			});
			this.connectTimer = setTimeout(() => {
				this.connectTimer = null;
				if (this.pc === pc && pc.connectionState !== 'connected') {
					this.fail(NO_DIRECT_PATH_ERROR);
				}
			}, CONNECT_TIMEOUT_MS);

			this.phase('connecting');
			this.consumeIceStream();
		} catch (e) {
			if (gen !== this.gen) return;
			if (!this.wasConnected && !this.triedAfresh && wantsFreshTry(e)) {
				this.triedAfresh = true;
				await this.teardown();
				await new Promise((r) => setTimeout(r, FRESH_TRY_MS));
				if (this.target === target) await this.connect();
				return;
			}
			if ((this.wasConnected || this.opened) && nothingRunning(e)) {
				this.end(this.hadApp ? APP_CLOSED : NOTHING_RUNNING);
				return;
			}
			this.fail(explain(e));
		}
	}

	private async noteApp(pc: RTCPeerConnection): Promise<void> {
		if (this.hadApp) return;
		await fetchSessionStatus();
		const up = $sessionStatus.get()?.appRunning;
		if (this.pc === pc && typeof up === 'boolean') this.hadApp = up;
	}

	// SSE over fetch (EventSource can't send the Authorization header).
	// `lastEventId` is a resumable cursor fed back as ?since= on reconnect.
	private consumeIceStream(): void {
		const abort = new AbortController();
		this.iceAbort = abort;
		let cursor: string | null = null;

		const run = async (): Promise<void> => {
			while (!abort.signal.aborted && this.sessionId && this.pc) {
				try {
					const headers = await getAuthHeaders();
					if (!headers) return;
					const qs = cursor
						? `?since=${encodeURIComponent(cursor)}`
						: '';
					const resp = await fetch(
						`${WEBRTC_BASE}/sessions/${this.sessionId}/ice/stream${qs}`,
						{ headers, signal: abort.signal },
					);
					if (!resp.ok || !resp.body) {
						throw new Error(`ice stream → HTTP ${resp.status}`);
					}
					const reader = resp.body.getReader();
					const decoder = new TextDecoder();
					let buffer = '';
					for (;;) {
						const { done, value } = await reader.read();
						if (done) break;
						buffer += decoder.decode(value, { stream: true });
						let idx: number;
						while ((idx = buffer.indexOf('\n\n')) !== -1) {
							const raw = buffer.slice(0, idx);
							buffer = buffer.slice(idx + 2);
							const next = this.handleSseEvent(raw);
							if (next) cursor = next;
						}
					}
				} catch (e) {
					if (abort.signal.aborted) return;
					console.warn('[vibeshine] ice stream retry:', e);
				}
				await new Promise((r) => setTimeout(r, ICE_REFETCH_MS));
			}
		};
		void run();
	}

	private handleSseEvent(raw: string): string | null {
		let event = 'message';
		let data = '';
		let id: string | null = null;
		for (const line of raw.split('\n')) {
			if (line.startsWith('event:')) event = line.slice(6).trim();
			else if (line.startsWith('data:')) data += line.slice(5).trim();
			else if (line.startsWith('id:')) id = line.slice(3).trim();
		}
		if (event === 'candidate' && data && this.pc) {
			try {
				const c = JSON.parse(data) as IceCandidatePayload;
				if (c.candidate && isWireguardCandidate(c.candidate)) return id;
				void this.pc
					.addIceCandidate({
						candidate: c.candidate ?? '',
						sdpMid: c.sdpMid ?? undefined,
						sdpMLineIndex: c.sdpMLineIndex ?? undefined,
					})
					.catch((e) =>
						console.warn('[vibeshine] addIceCandidate failed:', e),
					);
			} catch (e) {
				console.warn('[vibeshine] bad candidate event:', e);
			}
		}
		return id;
	}

	private fail(message: string): void {
		this.lost('error', message);
	}

	/** Tears the attempt down, then retries if the stream had been up, else shows the error. */
	private lost(drop: StreamDrop, message: string): void {
		void this.teardown();
		if ($playerState.get() === 'auth-required') return;
		const delay = nextReconnectDelay(
			drop,
			this.wasConnected,
			this.attempts,
		);
		if (delay === null || !this.target) {
			this.attempts = 0;
			$reconnectAttempt.set(0);
			$lastError.set(message);
			$playerState.set('error');
			return;
		}
		this.attempts++;
		$reconnectAttempt.set(this.attempts);
		$playerState.set('reconnecting');
		this.retryTimer = setTimeout(() => {
			this.retryTimer = null;
			void this.connect();
		}, delay);
	}

	/** The host keeps a stream up after its app exits, showing the bare desktop; this ends ours instead. */
	private watchApp(): void {
		if (this.appWatch) return;
		this.appWatch = setInterval(() => {
			void fetchSessionStatus().then(() => {
				if (!this.appWatch) return;
				const verdict = judgeAppStatus(
					this.sawApp,
					$sessionStatus.get()?.appRunning,
				);
				if (verdict === 'running') this.sawApp = true;
				if (verdict === 'ended') void this.appClosed();
			});
		}, APP_WATCH_MS);
	}

	private stopAppWatch(): void {
		if (this.appWatch) clearInterval(this.appWatch);
		this.appWatch = null;
	}

	private async appClosed(): Promise<void> {
		this.cancelRetry();
		this.target = null;
		await this.teardown();
		$lastError.set(APP_CLOSED_MESSAGE);
		$playerState.set('error');
	}

	private cancelRetry(): void {
		if (this.retryTimer) clearTimeout(this.retryTimer);
		this.retryTimer = null;
		this.attempts = 0;
		$reconnectAttempt.set(0);
	}

	private clearGrace(): void {
		if (this.graceTimer) clearTimeout(this.graceTimer);
		this.graceTimer = null;
	}

	private clearConnectTimer(): void {
		if (this.connectTimer) clearTimeout(this.connectTimer);
		this.connectTimer = null;
	}

	startStats(pc: RTCPeerConnection): void {
		this.stopStats();
		const stopSampler = startStatsSampler(pc);
		const frozen = frameWatch();
		const since = Date.now();
		let frames = 0;
		const unwatch = $streamStats.listen((stats) => {
			if (this.pc !== pc || !stats) return;
			const now = Date.now();
			const decoded = stats.framesDecoded ?? 0;
			if (decoded > frames && now - since >= SETTLED_MS) {
				this.attempts = 0;
				$reconnectAttempt.set(0);
			}
			frames = decoded;
			if (!frozen(stats.framesDecoded, now, document.hidden)) return;
			if (decoded === 0) this.changeCodec();
			this.lost('disconnected', STREAM_FROZEN_MESSAGE);
		});
		this.stopSampler = () => {
			unwatch();
			stopSampler();
		};
	}

	/** The stream connected and never showed a frame: the next try asks for another codec. */
	private changeCodec(): void {
		if (!this.codec || !this.target) return;
		passOver(this.codec);
		const left = browserCodecs();
		const codec = resolveCodec('auto', left);
		const fallback = codecsAfter(codec, left);
		this.target.config = { ...this.target.config, codec, fallback };
	}

	stopStats(): void {
		this.stopSampler?.();
		this.stopSampler = null;
	}

	/** A user stop: never followed by a retry. */
	async stop(resetState = true): Promise<void> {
		this.cancelRetry();
		this.target = null;
		if (playing === this) playing = null;
		await this.teardown();
		if (resetState) {
			$playerState.set('idle');
		}
	}

	/** Over for a reason the viewer should read; never followed by a retry. */
	end(message: string): void {
		const was = $playerState.get();
		void this.stop(false);
		if (!ACTIVE.includes(was)) return;
		$lastError.set(message);
		$playerState.set('ended');
	}

	/** The page is going away: a session left mid-negotiation would hold the host's settings. */
	leave(): void {
		const id = this.sessionId;
		this.sessionId = null;
		if (id && lastHeaders) {
			void fetch(`${WEBRTC_BASE}/sessions/${id}`, {
				method: 'DELETE',
				headers: lastHeaders,
				keepalive: true,
			}).catch(() => undefined);
		}
		// Seen only if Back brings the page out of the browser's cache.
		this.end(LEFT_PAGE);
	}

	private async teardown(): Promise<void> {
		this.gen++;
		this.clearConnectTimer();
		this.clearGrace();
		this.stopStats();
		this.stopAppWatch();
		this.iceAbort?.abort();
		$muted.set(false);
		this.iceAbort = null;
		this.input = null;
		this.pc?.close();
		this.pc = null;
		if (this.sessionId) {
			const id = this.sessionId;
			this.sessionId = null;
			await api(`/sessions/${id}`, {
				method: 'DELETE',
				keepalive: true,
			}).catch(() => undefined);
		}
	}
}

const PROXY_BASE = '/dashboard/vibeshine/proxy';

export interface VibeshineApp {
	name?: string;
	id?: number | string;
	uuid?: string;
	index?: number;
	[key: string]: unknown;
}

export interface SessionStatus {
	activeSessions?: number;
	appRunning?: boolean;
	appName?: string;
	[key: string]: unknown;
}

export const $apps = atom<VibeshineApp[] | null>(null);
export const $appsStatus = atom<'idle' | 'loading' | 'ok' | 'error'>('idle');
export const $selectedApp = atom<VibeshineApp | null>(null);
export const $sessionStatus = atom<SessionStatus | null>(null);
export const $controlError = atom<string | null>(null);
/** Bumped by the apps panel; the player starts $selectedApp on each change. */
export const $playRequest = atom(0);

export function requestPlay(): void {
	$playRequest.set($playRequest.get() + 1);
}

export async function hostApi<T>(
	path: string,
	init?: { method?: string; body?: unknown },
): Promise<T> {
	const headers = await getAuthHeaders();
	if (!headers) {
		$playerState.set('auth-required');
		throw new Error('not authenticated');
	}
	const resp = await fetch(`${PROXY_BASE}${path}`, {
		method: init?.method ?? 'GET',
		headers,
		body: init?.body !== undefined ? JSON.stringify(init.body) : undefined,
		signal: AbortSignal.timeout(
			init?.method ? WRITE_TIMEOUT_MS : READ_TIMEOUT_MS,
		),
	});
	if (!resp.ok) {
		throw new ApiError(
			resp.status,
			`${init?.method ?? 'GET'} ${path} → HTTP ${resp.status}`,
		);
	}
	const text = await resp.text();
	return (text ? JSON.parse(text) : {}) as T;
}

/** The caller's MachineCap bits on a machine; null when the list cannot be read. */
export async function fetchMachineCaps(slug: string): Promise<number | null> {
	try {
		if (!(await getAuthHeaders())) return 0;
		const { machines } = MachineListSchema.parse(
			await getSupa().rpc('kbve_machine_list'),
		);
		return machines.find((m) => m.slug === slug)?.caps ?? 0;
	} catch {
		return null;
	}
}

export function appNumericId(app: VibeshineApp): number | null {
	const id = Number(app.id);
	return Number.isFinite(id) ? id : null;
}

export async function fetchApps(): Promise<void> {
	$appsStatus.set('loading');
	try {
		const data = await hostApi<{ apps?: VibeshineApp[] } | VibeshineApp[]>(
			'/api/apps',
		);
		const apps = Array.isArray(data) ? data : (data.apps ?? []);
		$apps.set(apps);
		$appsStatus.set('ok');
		if (!$selectedApp.get() && apps.length) {
			$selectedApp.set(
				apps.find((a) => appNumericId(a) !== null) ?? null,
			);
		}
	} catch (e) {
		$controlError.set(explain(e));
		$appsStatus.set('error');
	}
}

export async function fetchSessionStatus(): Promise<void> {
	try {
		const data = await hostApi<SessionStatus>('/api/session/status');
		$sessionStatus.set(data);
	} catch {
		$sessionStatus.set(null);
	}
}

let closing = false;
/** The host stops answering for a few seconds while it ends an app, so an error is believed only if the app still runs. */
const CLOSE_RECHECK_MS = 3000;

export async function closeApp(): Promise<void> {
	if (closing) return;
	closing = true;
	$controlError.set(null);
	try {
		await hostApi('/api/apps/close', { method: 'POST', body: {} });
		playing?.end(YOU_CLOSED);
		await fetchSessionStatus();
	} catch (e) {
		await new Promise((r) => setTimeout(r, CLOSE_RECHECK_MS));
		await fetchSessionStatus();
		if ($sessionStatus.get()?.appRunning !== false)
			$controlError.set(explain(e));
	} finally {
		closing = false;
	}
}

/** Bumped before every session is ended, so this page's own player leaves cleanly first. */
export const $leaveRequest = atom(0);
let ending = false;

/** Ends every WebRTC session on the host; the host gives its monitor back once none is left. */
export async function endAllSessions(): Promise<void> {
	if (ending) return;
	ending = true;
	$controlError.set(null);
	try {
		$leaveRequest.set($leaveRequest.get() + 1);
		const list = await api<SessionListResponse>('/sessions');
		const ids = (list.sessions ?? [])
			.map((s) => s.id)
			.filter((id): id is string => typeof id === 'string' && id !== '');
		const results = await Promise.allSettled(
			ids.map((id) => api(`/sessions/${id}`, { method: 'DELETE' })),
		);
		const failed = results.filter((r) => r.status === 'rejected').length;
		if (failed)
			$controlError.set(
				`${failed} of ${ids.length} session${ids.length > 1 ? 's' : ''} did not end; try again.`,
			);
	} catch (e) {
		$controlError.set(explain(e));
	} finally {
		ending = false;
		await refreshSessions().catch(() => undefined);
	}
}
