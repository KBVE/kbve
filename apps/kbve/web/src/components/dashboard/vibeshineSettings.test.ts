import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

const {
	DEFAULT_SETTINGS,
	parseSettings,
	resolveCodec,
	supportedCodecs,
	toStreamConfig,
	$streamSettings,
} = await import('./vibeshineSettings');
const { DEFAULT_STREAM_CONFIG } = await import('./vibeshineService');

describe('vibeshine settings', () => {
	it('defaults to the stream config the player always used', () => {
		expect(toStreamConfig(DEFAULT_SETTINGS, ['h264'])).toEqual(
			DEFAULT_STREAM_CONFIG,
		);
		expect($streamSettings.get()).toEqual(DEFAULT_SETTINGS);
	});

	it('keeps valid settings as they are', () => {
		const s = {
			resolution: '1440p',
			fps: 120,
			bitrateKbps: 50000,
			codec: 'av1',
		};
		expect(parseSettings(s)).toEqual(s);
		expect(toStreamConfig(parseSettings(s))).toEqual({
			width: 2560,
			height: 1440,
			fps: 120,
			bitrateKbps: 50000,
			codec: 'av1',
		});
	});

	it('turns junk into defaults', () => {
		for (const raw of [null, undefined, 'x', 42, [], {}]) {
			expect(parseSettings(raw)).toEqual(DEFAULT_SETTINGS);
		}
		expect(
			parseSettings({
				resolution: '4k',
				fps: 'fast',
				bitrateKbps: NaN,
				codec: 'vp9',
			}),
		).toEqual(DEFAULT_SETTINGS);
		expect(parseSettings({ resolution: 'toString' }).resolution).toBe(
			DEFAULT_SETTINGS.resolution,
		);
	});

	it('snaps out-of-range numbers to the nearest preset', () => {
		const s = parseSettings({ fps: 1000, bitrateKbps: 1 });
		expect(s.fps).toBe(120);
		expect(s.bitrateKbps).toBe(5000);
		expect(parseSettings({ fps: 59, bitrateKbps: 1e9 })).toMatchObject({
			fps: 60,
			bitrateKbps: 50000,
		});
	});

	it('offers only codecs the browser can decode', () => {
		expect(
			supportedCodecs([
				{ mimeType: 'video/VP8' },
				{ mimeType: 'video/H264' },
				{ mimeType: 'video/AV1' },
			]),
		).toEqual(['h264', 'av1']);
		expect(
			supportedCodecs([
				{ mimeType: 'video/H265' },
				{ mimeType: 'video/H264' },
			]),
		).toEqual(['h264', 'hevc']);
		expect(supportedCodecs(null)).toEqual(['h264']);
		expect(supportedCodecs([{ mimeType: 'video/VP9' }])).toEqual(['h264']);
	});
});

describe('vibeshine codec choice', () => {
	it('auto takes the best codec the browser decodes', () => {
		expect(resolveCodec('auto', ['h264', 'hevc', 'av1'])).toBe('hevc');
		expect(resolveCodec('auto', ['h264', 'av1'])).toBe('av1');
		expect(resolveCodec('auto', ['h264', 'hevc'])).toBe('hevc');
		expect(resolveCodec('auto', ['h264'])).toBe('h264');
		expect(resolveCodec('auto', [])).toBe('h264');
	});

	it('a chosen codec stands while the browser decodes it', () => {
		expect(resolveCodec('h264', ['h264', 'av1'])).toBe('h264');
		expect(resolveCodec('av1', ['h264'])).toBe('h264');
	});

	it('keeps auto through a reload', () => {
		expect(parseSettings({ codec: 'auto' }).codec).toBe('auto');
		expect(DEFAULT_SETTINGS.codec).toBe('auto');
	});
});
