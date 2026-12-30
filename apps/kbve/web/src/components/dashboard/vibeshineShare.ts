import type { StreamConfig } from './vibeshineService';
import { CODEC_LABEL, type Codec } from './vibeshineSettings';

export interface HostSession {
	id?: string;
	video?: boolean;
	has_remote_offer?: boolean;
	width?: number | null;
	height?: number | null;
	fps?: number | null;
	bitrate_kbps?: number | null;
	codec?: string | null;
	hdr?: boolean | null;
	[key: string]: unknown;
}

export interface SharedConfig extends StreamConfig {
	hdr: boolean;
}

function codecOf(name: unknown): StreamConfig['codec'] | null {
	const key = String(name ?? '')
		.toLowerCase()
		.replace(/[^a-z0-9]/g, '');
	if (key === 'h264' || key === 'av1') return key;
	return key === 'hevc' || key === 'h265' ? 'hevc' : null;
}

/** The settings of the stream already running, which the host requires every viewer to match. */
export function sharedConfig(
	sessions: readonly HostSession[] | null | undefined,
): SharedConfig | null {
	for (const s of sessions ?? []) {
		const codec = codecOf(s.codec);
		if (
			s.video === false ||
			!s.width ||
			!s.height ||
			!s.fps ||
			!s.bitrate_kbps ||
			!codec
		)
			continue;
		return {
			width: s.width,
			height: s.height,
			fps: s.fps,
			bitrateKbps: s.bitrate_kbps,
			codec,
			hdr: s.hdr === true,
		};
	}
	return null;
}

/** Sessions that got as far as an offer; one abandoned before that has nobody behind it. */
export function viewerCount(
	sessions: readonly HostSession[] | null | undefined,
): number {
	return (sessions ?? []).filter(
		(s) => s.video !== false && s.has_remote_offer !== false,
	).length;
}

/** The sessions worth joining: none when all that is left is an abandoned one this browser cannot show, so Play asks the host instead. */
export function worthJoining(
	sessions: readonly HostSession[] | null | undefined,
	codecs: readonly Codec[],
): readonly HostSession[] {
	const c = sharedConfig(sessions);
	if (c && !codecs.includes(c.codec) && viewerCount(sessions) === 0)
		return [];
	return sessions ?? [];
}

/** Why this browser cannot show the stream already running, or null when it can; joining anyway is a black screen. */
export function cannotPlay(
	shared: SharedConfig | null,
	codecs: readonly Codec[],
): string | null {
	if (!shared || codecs.includes(shared.codec)) return null;
	const works = codecs.map((c) => CODEC_LABEL[c]).join(' or ');
	return `The stream already running uses ${CODEC_LABEL[shared.codec]}, which this browser cannot show. Try another browser, or ask whoever is connected to start again in ${works}.`;
}

/** What pressing Play will do when a stream is already running, or null when it will start one. */
export function joinNotice(
	sessions: readonly HostSession[] | null | undefined,
): string | null {
	const c = sharedConfig(sessions);
	if (!c) return null;
	const n = viewerCount(sessions);
	const who =
		n === 0
			? 'A stream is already running.'
			: n === 1
				? '1 person is connected.'
				: `${n} people are connected.`;
	return `${who} You will join watching, at ${c.width}×${c.height}, ${c.fps} fps, ${c.bitrateKbps / 1000} Mbps.`;
}

/** Strict serde body: optional fields are left out, never null. A null app joins whatever is running; `resume` has the host refuse when nothing is. */
export function sessionBody(
	config: StreamConfig & { hdr?: boolean },
	appId: number | null,
	resume = false,
): Record<string, unknown> {
	return {
		audio: true,
		host_audio: true,
		video: true,
		encoded: true,
		width: config.width,
		height: config.height,
		fps: config.fps,
		bitrate_kbps: config.bitrateKbps,
		codec: config.codec,
		hdr: config.hdr ?? false,
		...(appId === null ? {} : { app_id: appId }),
		resume,
		video_pacing_mode: 'balanced',
		video_pacing_slack_ms: 2,
		video_max_frame_age_ms: 100,
	};
}
