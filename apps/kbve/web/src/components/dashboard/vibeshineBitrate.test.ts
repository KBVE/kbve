import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

const { withBitrateHints } = await import('./vibeshineService');

const OFFER = [
	'v=0',
	'o=- 1 2 IN IP4 127.0.0.1',
	's=-',
	'm=audio 9 UDP/TLS/RTP/SAVPF 111',
	'c=IN IP4 0.0.0.0',
	'a=rtpmap:111 opus/48000/2',
	'a=fmtp:111 minptime=10;useinbandfec=1',
	'm=video 9 UDP/TLS/RTP/SAVPF 96 97 45 98',
	'c=IN IP4 0.0.0.0',
	'b=AS:500',
	'a=mid:1',
	'a=rtpmap:96 H264/90000',
	'a=fmtp:96 profile-level-id=42e01f;packetization-mode=1',
	'a=rtpmap:97 rtx/90000',
	'a=fmtp:97 apt=96',
	'a=rtpmap:45 AV1/90000',
	'a=rtpmap:98 red/90000',
	'',
].join('\r\n');

const HINT =
	'x-google-min-bitrate=2000;x-google-start-bitrate=8000;x-google-max-bitrate=20000';

describe('vibeshine bitrate hints', () => {
	const out = withBitrateHints(OFFER, 20000);
	const lines = out.split('\r\n');

	it('bounds every video codec and nothing else', () => {
		expect(lines).toContain(
			`a=fmtp:96 profile-level-id=42e01f;packetization-mode=1;${HINT}`,
		);
		expect(lines).toContain(`a=fmtp:45 ${HINT}`);
		expect(lines).toContain('a=fmtp:97 apt=96');
		expect(lines).toContain('a=fmtp:111 minptime=10;useinbandfec=1');
		expect(out).not.toMatch(/a=fmtp:98 /);
	});

	it('puts one b=AS at the ceiling under the video c= line', () => {
		const at = lines.indexOf('b=AS:20000');
		expect(lines[at - 1]).toBe('c=IN IP4 0.0.0.0');
		expect(lines[at - 2]).toMatch(/^m=video/);
		expect(out).not.toContain('b=AS:500');
		expect(out.match(/b=AS:/g)).toHaveLength(1);
	});

	it('never starts or floors above a low ceiling', () => {
		expect(withBitrateHints(OFFER, 1500)).toContain(
			'x-google-min-bitrate=1500;x-google-start-bitrate=1500;x-google-max-bitrate=1500',
		);
	});

	it('keeps the line endings and trailing newline', () => {
		expect(out.endsWith('\r\n')).toBe(true);
		expect(withBitrateHints(OFFER.replaceAll('\r\n', '\n'), 20000)).not.toContain('\r');
	});
});
