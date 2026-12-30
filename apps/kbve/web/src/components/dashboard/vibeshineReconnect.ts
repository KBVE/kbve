export const RECONNECT_DELAYS_MS = [1000, 2000, 4000] as const;
export const MAX_RECONNECTS = RECONNECT_DELAYS_MS.length;
export const DISCONNECT_GRACE_MS = 3000;

/** How a stream ended: a connection drop, a failed attempt, or the user. */
export type StreamDrop = 'disconnected' | 'failed' | 'error' | 'user';

export type ConnectionVerdict =
	'connected' | 'grace' | 'drop' | 'no-direct-path' | 'ignore';

/** What a peer connection state means, given whether this chain of attempts has ever streamed. */
export function judgeConnectionState(
	state: RTCPeerConnectionState,
	wasConnected: boolean,
): ConnectionVerdict {
	switch (state) {
		case 'connected':
			return 'connected';
		case 'disconnected':
			return wasConnected ? 'grace' : 'ignore';
		case 'failed':
			return wasConnected ? 'drop' : 'no-direct-path';
		default:
			return 'ignore';
	}
}

/** Delay before the next retry, or null when none is owed. */
export function nextReconnectDelay(
	drop: StreamDrop,
	wasConnected: boolean,
	attemptsMade: number,
): number | null {
	if (drop === 'user' || !wasConnected) return null;
	return RECONNECT_DELAYS_MS[attemptsMade] ?? null;
}

/** The host sends at least ~10 fps even of a still screen, so this long without a new frame is a frozen stream. */
export const FROZEN_MS = 8000;
/** Longer than a freeze takes to show, so a stream that only ever connects runs out of retries. */
export const SETTLED_MS = 30_000;
export const STREAM_FROZEN_MESSAGE = 'The picture froze, and reconnecting did not bring it back.';

/** Says, sample by sample, whether the decoded-frame count has stood still for FROZEN_MS; a hidden tab's time does not count. */
export function frameWatch(): (
	framesDecoded: number | null,
	nowMs: number,
	hidden: boolean,
) => boolean {
	let last: number | null = null;
	let since = 0;
	return (frames, now, hidden) => {
		if (hidden || frames === null || frames !== last) {
			last = frames;
			since = now;
			return false;
		}
		return now - since >= FROZEN_MS;
	};
}

export const APP_WATCH_MS = 5000;
export const APP_CLOSED_MESSAGE = 'The app closed, so the stream ended.';

/** What a status poll says of the stream's app; only one seen running can end, so Desktop never does. */
export function judgeAppStatus(
	sawRunning: boolean,
	appRunning: boolean | undefined,
): 'running' | 'ended' | 'unknown' {
	if (appRunning === true) return 'running';
	return sawRunning && appRunning === false ? 'ended' : 'unknown';
}

export function reconnectLabel(attempt: number): string {
	return `Reconnecting… (${attempt}/${MAX_RECONNECTS})`;
}
