import { atom } from 'nanostores';

export interface StreamStats {
	rttMs: number | null;
	fps: number | null;
	bitrateKbps: number | null;
	packetLossPct: number | null;
	jitterMs: number | null;
	decodeMs: number | null;
	pairType: string | null;
	codec: string | null;
	framesDecoded: number | null;
}

/** One entry of an RTCStatsReport; only the fields read here. */
export interface StatLike {
	id: string;
	type: string;
	timestamp: number;
	[key: string]: unknown;
}

export const $streamStats = atom<StreamStats | null>(null);

const SAMPLE_MS = 1000;

function num(v: unknown): number | null {
	return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

function byId(stats: Iterable<StatLike>): Map<string, StatLike> {
	const m = new Map<string, StatLike>();
	for (const s of stats) m.set(s.id, s);
	return m;
}

function selectedPair(all: Map<string, StatLike>): StatLike | null {
	for (const s of all.values()) {
		if (
			s.type !== 'transport' ||
			typeof s.selectedCandidatePairId !== 'string'
		)
			continue;
		const pair = all.get(s.selectedCandidatePairId);
		if (pair) return pair;
	}
	for (const s of all.values()) {
		if (s.type !== 'candidate-pair' || s.state !== 'succeeded') continue;
		if (s.nominated || s.selected) return s;
	}
	return null;
}

function inboundVideo(all: Map<string, StatLike>): StatLike | null {
	for (const s of all.values()) {
		if (s.type === 'inbound-rtp' && (s.kind ?? s.mediaType) === 'video')
			return s;
	}
	return null;
}

function delta(
	cur: StatLike,
	prev: StatLike | null,
	key: string,
): number | null {
	const a = num(cur[key]);
	const b = prev ? num(prev[key]) : null;
	return a !== null && b !== null && a >= b ? a - b : null;
}

export function summarize(
	prev: Iterable<StatLike> | null,
	report: Iterable<StatLike>,
): StreamStats {
	const all = byId(report);
	const before = prev ? byId(prev) : null;
	const out: StreamStats = {
		rttMs: null,
		fps: null,
		bitrateKbps: null,
		packetLossPct: null,
		jitterMs: null,
		decodeMs: null,
		pairType: null,
		codec: null,
		framesDecoded: null,
	};

	const pair = selectedPair(all);
	if (pair) {
		const rtt = num(pair.currentRoundTripTime);
		if (rtt !== null) out.rttMs = rtt * 1000;
		const local = all.get(String(pair.localCandidateId));
		const remote = all.get(String(pair.remoteCandidateId));
		if (local?.candidateType || remote?.candidateType)
			out.pairType = `${local?.candidateType ?? '?'}↔${remote?.candidateType ?? '?'}`;
	}

	let bytes = 0;
	let dtMs: number | null = null;
	for (const s of all.values()) {
		if (s.type !== 'inbound-rtp') continue;
		const p = before?.get(s.id) ?? null;
		const d = delta(s, p, 'bytesReceived');
		if (d === null || !p) continue;
		bytes += d;
		const dt = s.timestamp - p.timestamp;
		if (dt > 0) dtMs = Math.max(dtMs ?? 0, dt);
	}
	if (dtMs) out.bitrateKbps = (bytes * 8) / dtMs;

	const video = inboundVideo(all);
	if (video) {
		const p = before?.get(video.id) ?? null;
		const dt = p ? (video.timestamp - p.timestamp) / 1000 : 0;
		const decoded = delta(video, p, 'framesDecoded');
		out.fps =
			num(video.framesPerSecond) ??
			(decoded !== null && dt > 0 ? decoded / dt : null);

		out.framesDecoded = num(video.framesDecoded);

		const lost = delta(video, p, 'packetsLost');
		const received = delta(video, p, 'packetsReceived');
		if (lost !== null && received !== null && lost + received > 0)
			out.packetLossPct = (lost / (lost + received)) * 100;

		const jitter = num(video.jitter);
		if (jitter !== null) out.jitterMs = jitter * 1000;

		const decodeTime = delta(video, p, 'totalDecodeTime');
		if (decodeTime !== null && decoded)
			out.decodeMs = (decodeTime / decoded) * 1000;

		const codec = all.get(String(video.codecId));
		if (typeof codec?.mimeType === 'string')
			out.codec = codec.mimeType.replace(/^video\//i, '');
	}

	return out;
}

/** Polls `pc.getStats()` into `$streamStats` until the returned stop is called. */
export function startStatsSampler(pc: RTCPeerConnection): () => void {
	let prev: StatLike[] | null = null;
	let stopped = false;
	const tick = async (): Promise<void> => {
		try {
			const report = await pc.getStats();
			if (stopped) return;
			const cur = [...report.values()] as StatLike[];
			$streamStats.set(summarize(prev, cur));
			prev = cur;
		} catch {
			// a closing pc rejects getStats
		}
	};
	void tick();
	const timer = setInterval(() => void tick(), SAMPLE_MS);
	return () => {
		stopped = true;
		clearInterval(timer);
		$streamStats.set(null);
	};
}
