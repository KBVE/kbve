import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

const { isWireguardCandidate, stripWireguardCandidates } =
	await import('./vibeshineService');

const LAN =
	'a=candidate:1 1 udp 2122260223 192.168.1.40 47998 typ host generation 0';
const WG =
	'a=candidate:2 1 udp 2122194687 10.10.0.5 47998 typ host generation 0';

describe('vibeshine ice', () => {
	it('flags WireGuard candidates only', () => {
		expect(isWireguardCandidate(WG)).toBe(true);
		expect(isWireguardCandidate(WG.slice(2))).toBe(true);
		expect(
			isWireguardCandidate(
				'candidate:3 1 udp 1 10.10.255.254 9 typ host',
			),
		).toBe(true);
		expect(isWireguardCandidate(LAN)).toBe(false);
		expect(
			isWireguardCandidate('candidate:4 1 udp 1 10.11.0.5 9 typ host'),
		).toBe(false);
		expect(
			isWireguardCandidate('candidate:5 1 udp 1 110.10.0.5 9 typ host'),
		).toBe(false);
		expect(
			isWireguardCandidate(
				'candidate:6 1 udp 1 4f2a-10-10.local 9 typ host',
			),
		).toBe(false);
		expect(isWireguardCandidate('c=IN IP4 10.10.0.5')).toBe(false);
	});

	it('strips WireGuard candidate lines from the answer', () => {
		const sdp = [
			'v=0',
			'm=video 9 UDP/TLS/RTP/SAVPF 96',
			LAN,
			WG,
			'a=end-of-candidates',
			'',
		].join('\r\n');
		expect(stripWireguardCandidates(sdp)).toBe(
			[
				'v=0',
				'm=video 9 UDP/TLS/RTP/SAVPF 96',
				LAN,
				'a=end-of-candidates',
				'',
			].join('\r\n'),
		);
	});
});
