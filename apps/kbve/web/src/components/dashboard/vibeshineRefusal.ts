export class ApiError extends Error {
	constructor(
		readonly status: number,
		message: string,
	) {
		super(message);
	}
}

export const OFFLINE_ERROR =
	'Could not reach kbve.com. Check your connection and try again.';

export const SLOW_ERROR =
	'The server took too long to answer. Try again in a minute.';

/** The host's answer to `resume` with nothing running. */
export function nothingRunning(e: unknown): boolean {
	return (
		e instanceof ApiError &&
		e.status === 400 &&
		/no running app|no app is running/i.test(e.message)
	);
}

/** 410: the proxy gave up on the session before the offer. 504: the host was slow and may be ready by now. */
export function wantsFreshTry(e: unknown): boolean {
	return e instanceof ApiError && (e.status === 410 || e.status === 504);
}

/** The host has lost, or never had, the encoder for the codec asked of it. */
export function codecRefused(e: unknown): boolean {
	return (
		e instanceof ApiError &&
		e.status === 400 &&
		/\b(HEVC|AV1)\b.*not (available|supported)/i.test(e.message)
	);
}

// Matched on the host's own wording, in Vibeshine's webrtc_stream.cpp.
function explainHost(said: string): string {
	if (/differ/i.test(said))
		return 'The host is already streaming with other settings. Try again in a moment, or ask whoever is connected to disconnect. Stop running app also works, but closes it for everyone.';
	if (/RTSP/.test(said))
		return 'Someone is playing on this machine through Moonlight. Ask them to disconnect, then press Play.';
	if (/no running app/i.test(said))
		return 'Nothing is running on the host. Press Play to start it.';
	if (/still being released/i.test(said))
		return 'The last app is still closing. Try again in a few seconds.';
	return said;
}

/** What went wrong and what to do about it, for whoever is at the page. */
export function explain(e: unknown): string {
	if (!(e instanceof ApiError))
		return e instanceof Error ? e.message : String(e);
	switch (e.status) {
		case 400:
			return explainHost(e.message);
		case 401:
			return 'Your sign-in has expired. Sign in again.';
		case 403:
			return /someone else/i.test(e.message)
				? 'That stream belongs to another account. Press Play to open your own.'
				: 'Your account is not allowed to do this. Ask an admin for access.';
		case 410:
			return 'The stream took too long to start, so it was closed. Press Play to try again.';
		case 429:
			return 'Too many streams are open on this account. Close one on another tab or device, or wait a minute and try again.';
		case 502:
			return 'The Windows machine is not answering. It may be off or restarting.';
		case 503:
			return /not configured/i.test(e.message)
				? 'Remote play is not set up on the server. Ask an admin.'
				: 'The server is busy opening other streams. Try again in a minute.';
		case 504:
			return 'The Windows machine took too long to answer. Try again in a minute.';
		default:
			return e.message;
	}
}
