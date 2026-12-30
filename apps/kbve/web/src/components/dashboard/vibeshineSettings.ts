import { persistentAtom } from '@nanostores/persistent';
import type { StreamConfig } from './vibeshineService';

export type Resolution = '720p' | '1080p' | '1440p';
export type Codec = StreamConfig['codec'];
/** Auto takes the best codec this browser decodes. */
export type CodecChoice = Codec | 'auto';

export interface StreamSettings {
	resolution: Resolution;
	fps: number;
	bitrateKbps: number;
	codec: CodecChoice;
}

export const RESOLUTIONS: Record<
	Resolution,
	{ width: number; height: number }
> = {
	'720p': { width: 1280, height: 720 },
	'1080p': { width: 1920, height: 1080 },
	'1440p': { width: 2560, height: 1440 },
};
export const FPS_OPTIONS = [30, 60, 120] as const;
export const BITRATE_OPTIONS_KBPS = [
	5000, 10000, 15000, 20000, 30000, 40000, 50000,
] as const;
export const CODECS: readonly Codec[] = ['h264', 'hevc', 'av1'];
/** HEVC and AV1 hold detail where H.264 smears; HEVC leads because AV1 from the gmktec kept freezing where HEVC held. */
export const CODEC_PREFERENCE: readonly Codec[] = ['hevc', 'av1', 'h264'];

export function resolveCodec(
	choice: CodecChoice,
	available: readonly Codec[],
): Codec {
	if (choice !== 'auto' && available.includes(choice)) return choice;
	return CODEC_PREFERENCE.find((c) => available.includes(c)) ?? 'h264';
}

/** What Auto tries, in order, once `codec` is refused. */
export function codecsAfter(
	codec: Codec,
	available: readonly Codec[],
): Codec[] {
	return CODEC_PREFERENCE.slice(CODEC_PREFERENCE.indexOf(codec) + 1).filter(
		(c) => available.includes(c),
	);
}

export const DEFAULT_SETTINGS: StreamSettings = {
	resolution: '1080p',
	fps: 60,
	bitrateKbps: 20000,
	codec: 'auto',
};

export const SETTINGS_KEY = 'vibeshine.settings';

function nearest(options: readonly number[], v: number): number {
	return options.reduce((best, o) =>
		Math.abs(o - v) < Math.abs(best - v) ? o : best,
	);
}

/** Any stored value becomes valid settings; unknown fields fall back to defaults, numbers snap to the nearest preset. */
export function parseSettings(raw: unknown): StreamSettings {
	const o = (raw && typeof raw === 'object' ? raw : {}) as Record<
		string,
		unknown
	>;
	const num = (v: unknown) =>
		typeof v === 'number' && Number.isFinite(v) ? v : null;
	const fps = num(o.fps);
	const bitrate = num(o.bitrateKbps);
	return {
		resolution:
			typeof o.resolution === 'string' &&
			Object.hasOwn(RESOLUTIONS, o.resolution)
				? (o.resolution as Resolution)
				: DEFAULT_SETTINGS.resolution,
		fps: fps === null ? DEFAULT_SETTINGS.fps : nearest(FPS_OPTIONS, fps),
		bitrateKbps:
			bitrate === null
				? DEFAULT_SETTINGS.bitrateKbps
				: nearest(BITRATE_OPTIONS_KBPS, bitrate),
		codec:
			o.codec === 'auto' || CODECS.includes(o.codec as Codec)
				? (o.codec as CodecChoice)
				: DEFAULT_SETTINGS.codec,
	};
}

export function toStreamConfig(
	s: StreamSettings,
	available: readonly Codec[] = CODECS,
): StreamConfig {
	const { width, height } = RESOLUTIONS[s.resolution];
	const codec = resolveCodec(s.codec, available);
	const config = {
		width,
		height,
		fps: s.fps,
		bitrateKbps: s.bitrateKbps,
		codec,
	};
	if (s.codec !== 'auto') return config;
	const fallback = codecsAfter(codec, available);
	return fallback.length ? { ...config, fallback } : config;
}

export const CODEC_LABEL: Record<Codec, string> = {
	h264: 'H.264',
	hevc: 'HEVC',
	av1: 'AV1',
};

const MIME_BY_CODEC: Record<Codec, string> = {
	h264: 'video/h264',
	hevc: 'video/h265',
	av1: 'video/av1',
};

/** Codecs this browser can decode, from `RTCRtpReceiver.getCapabilities('video').codecs`; h264 stands in when unknown. */
export function supportedCodecs(
	caps: readonly { mimeType: string }[] | null | undefined,
): Codec[] {
	if (!caps?.length) return ['h264'];
	const mimes = new Set(caps.map((c) => c.mimeType.toLowerCase()));
	const found = CODECS.filter((c) => mimes.has(MIME_BY_CODEC[c]));
	return found.length ? found : ['h264'];
}

const blank = new Set<Codec>();

/** A codec the browser offers but that never showed a frame is passed over until the page reloads; the last one stays. */
export function passOver(codec: Codec): void {
	if (browserCodecs().some((c) => c !== codec)) blank.add(codec);
}

export function browserCodecs(): Codec[] {
	try {
		return supportedCodecs(
			globalThis.RTCRtpReceiver?.getCapabilities?.('video')?.codecs,
		).filter((c) => !blank.has(c));
	} catch {
		return ['h264'];
	}
}

export const $streamSettings = persistentAtom<StreamSettings>(
	SETTINGS_KEY,
	DEFAULT_SETTINGS,
	{
		encode: JSON.stringify,
		decode: (s) => {
			try {
				return parseSettings(JSON.parse(s));
			} catch {
				return DEFAULT_SETTINGS;
			}
		},
	},
);
