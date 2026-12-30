import { describe, expect, it } from 'vitest';
import { summarize, type StatLike } from './vibeshineStats';

function snapshot(t: number, video: Partial<StatLike>, audioBytes: number) {
	return [
		{
			id: 'T1',
			type: 'transport',
			timestamp: t,
			selectedCandidatePairId: 'CP1',
		},
		{
			id: 'CP0',
			type: 'candidate-pair',
			timestamp: t,
			state: 'failed',
			nominated: true,
			currentRoundTripTime: 0.5,
		},
		{
			id: 'CP1',
			type: 'candidate-pair',
			timestamp: t,
			state: 'succeeded',
			nominated: true,
			currentRoundTripTime: 0.012,
			localCandidateId: 'L1',
			remoteCandidateId: 'R1',
		},
		{
			id: 'L1',
			type: 'local-candidate',
			timestamp: t,
			candidateType: 'host',
		},
		{
			id: 'R1',
			type: 'remote-candidate',
			timestamp: t,
			candidateType: 'srflx',
		},
		{ id: 'C1', type: 'codec', timestamp: t, mimeType: 'video/H264' },
		{
			id: 'IV',
			type: 'inbound-rtp',
			kind: 'video',
			timestamp: t,
			codecId: 'C1',
			...video,
		},
		{
			id: 'IA',
			type: 'inbound-rtp',
			kind: 'audio',
			timestamp: t,
			bytesReceived: audioBytes,
		},
	] as StatLike[];
}

describe('vibeshine stats summarize', () => {
	const prev = snapshot(
		1000,
		{
			bytesReceived: 1_000_000,
			framesDecoded: 600,
			totalDecodeTime: 1.2,
			packetsReceived: 10_000,
			packetsLost: 10,
			jitter: 0.004,
		},
		50_000,
	);
	const cur = snapshot(
		2000,
		{
			bytesReceived: 3_500_000,
			framesDecoded: 660,
			totalDecodeTime: 1.32,
			packetsReceived: 10_198,
			packetsLost: 12,
			jitter: 0.003,
		},
		62_500,
	);

	it('reads the selected pair, rates and per-frame decode cost', () => {
		const s = summarize(prev, cur);
		expect(s.rttMs).toBeCloseTo(12);
		expect(s.pairType).toBe('host↔srflx');
		expect(s.fps).toBeCloseTo(60);
		expect(s.bitrateKbps).toBeCloseTo(20_100);
		expect(s.packetLossPct).toBeCloseTo(1);
		expect(s.jitterMs).toBeCloseTo(3);
		expect(s.decodeMs).toBeCloseTo(2);
		expect(s.codec).toBe('H264');
		expect(s.framesDecoded).toBe(660);
	});

	it('prefers the reported framesPerSecond', () => {
		const withFps = cur.map((s) =>
			s.id === 'IV' ? { ...s, framesPerSecond: 59 } : s,
		);
		expect(summarize(prev, withFps).fps).toBe(59);
	});

	it('falls back to the nominated succeeded pair without a transport', () => {
		const s = summarize(
			null,
			cur.filter((x) => x.type !== 'transport'),
		);
		expect(s.rttMs).toBeCloseTo(12);
		expect(s.pairType).toBe('host↔srflx');
	});

	it('leaves deltas empty on the first sample', () => {
		const s = summarize(null, cur);
		expect(s.fps).toBeNull();
		expect(s.bitrateKbps).toBeNull();
		expect(s.packetLossPct).toBeNull();
		expect(s.decodeMs).toBeNull();
		expect(s.jitterMs).toBeCloseTo(3);
	});
});
