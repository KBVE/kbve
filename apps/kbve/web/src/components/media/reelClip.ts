/** Reel cuts at most this much into one clip. */
export const MAX_CLIP_SECS = 180;
const MIN_CLIP_SECS = 0.5;

export interface Marks {
	from: number | null;
	to: number | null;
}

export const NO_MARKS: Marks = { from: null, to: null };

/** A mark past the other one starts the span again from it. */
export function mark(m: Marks, which: 'from' | 'to', at: number): Marks {
	const t = Math.max(0, Math.round(at * 10) / 10);
	if (which === 'from')
		return { from: t, to: m.to !== null && m.to > t ? m.to : null };
	return { from: m.from !== null && m.from < t ? m.from : null, to: t };
}

export function clock(t: number): string {
	const s = Math.floor(t);
	const h = Math.floor(s / 3600);
	const mm = String(Math.floor(s / 60) % 60);
	const ss = String(s % 60).padStart(2, '0');
	return h ? `${h}:${mm.padStart(2, '0')}:${ss}` : `${mm}:${ss}`;
}

export interface ClipFacts {
	ready: boolean;
	note: string;
}

export function clipFacts(m: Marks): ClipFacts {
	if (m.from === null && m.to === null)
		return {
			ready: false,
			note: 'Mark where it starts and ends, up to 3 minutes.',
		};
	const from = m.from === null ? 'not set' : clock(m.from);
	const to = m.to === null ? 'not set' : clock(m.to);
	const span = `In ${from}, out ${to}`;
	if (m.from === null || m.to === null) return { ready: false, note: span };
	const secs = m.to - m.from;
	if (secs < MIN_CLIP_SECS) return { ready: false, note: `${span}: too short` };
	if (secs > MAX_CLIP_SECS)
		return { ready: false, note: `${span}: over 3 minutes` };
	return { ready: true, note: `${span}, ${Math.round(secs)} s` };
}

/** The path under the torrent for the marked span. Null audio is reel's default,
 * which is what plays where the player offers no choice. */
export function clipPath(key: string, m: Marks, audio: number | null): string {
	const q = new URLSearchParams({
		from: String(m.from ?? 0),
		to: String(m.to ?? 0),
	});
	if (audio !== null) q.set('audio', String(audio));
	return `/play/${encodeURIComponent(key)}/clip.mp4?${q}`;
}

const CLIP_REST_MS = 8000;

export interface ClipGate {
	shut(): boolean;
	pass(save: () => Promise<boolean>): Promise<void>;
	dispose(): void;
}

/** One save at a time, and a rest after each that went through. */
export function clipGate(changed: () => void): ClipGate {
	let saving = false;
	let rest: ReturnType<typeof setTimeout> | null = null;
	let gone = false;
	const shut = () => saving || rest !== null;
	return {
		shut,
		async pass(save) {
			if (shut()) return;
			saving = true;
			let saved = false;
			try {
				saved = await save();
			} finally {
				saving = false;
				if (!gone) {
					if (saved)
						rest = setTimeout(() => {
							rest = null;
							changed();
						}, CLIP_REST_MS);
					changed();
				}
			}
		},
		dispose() {
			gone = true;
			if (rest) clearTimeout(rest);
			rest = null;
		},
	};
}

/** What a refused clip check means to the person who asked. */
export function clipRefusal(status: number): string {
	switch (status) {
		case 202:
			return 'This file is still being prepared. Try again in a moment.';
		case 400:
			return 'Those marks cannot be cut from this file.';
		case 401:
		case 403:
			return 'Sign in again to save clips.';
		case 404:
			return 'This reel cannot be clipped yet.';
		case 503:
			return 'Every encoder is busy. Try again shortly.';
		default:
			return `Could not cut the clip (HTTP ${status}).`;
	}
}
