/** One entry of a picker. */
export interface Choice {
	index: number;
	label: string;
	lang?: string | null;
	rank?: number;
	forced?: boolean;
}

/** The best level, or the named one when it is there. */
export function pickLevel(all: Choice[], label: string | null): number | null {
	const named = all.find((q) => q.label === label);
	return (named ?? all[0])?.index ?? null;
}

/** The next level down from `from`, if there is one. */
export function lowerLevel(all: Choice[], from: number | null): number | null {
	const at = all.findIndex((q) => q.index === from);
	return at >= 0 ? (all[at + 1]?.index ?? null) : null;
}

/** The track in the remembered language; null when none is wanted or there. */
export function pickTrack(all: Choice[], lang: string | null): number | null {
	if (!lang) return null;
	return all.find((t) => (t.lang || 'und') === lang)?.index ?? null;
}

/** The server sends cues this far around what is asked for. */
export const MAX_SHIFT = 30;

/** Adds to a shift, in tenths, so that it lands on round numbers. */
export function addShift(from: number, by: number): number {
	const tenths = Math.round((from + by) * 10);
	const limit = MAX_SHIFT * 10;
	return Math.min(limit, Math.max(-limit, tenths)) / 10;
}

export function shiftLabel(secs: number): string {
	if (secs === 0) return 'in sync';
	const by = `${Math.abs(secs).toFixed(1)} s`;
	return secs > 0 ? `${by} later` : `${by} earlier`;
}

const OFF = 'off';

/** The subtitles to start with. Someone who has chosen gets what they chose;
 * someone who has not gets theirs when what is spoken is not their language,
 * and forced ones, which translate only what is foreign. */
export function pickSubtitle(
	all: Choice[],
	chosen: string | null,
	spoken: string | null | undefined,
	languages: readonly string[],
): number | null {
	if (chosen === OFF) return null;
	const full = all.filter((t) => !t.forced);
	if (chosen) {
		return pickTrack(full, chosen) ?? pickTrack(all, chosen);
	}
	const mine = languages.map((l) => l.slice(0, 2).toLowerCase());
	const first = (from: Choice[]) =>
		mine.map((l) => pickTrack(from, l)).find((i) => i !== null) ?? null;
	const foreign = !!spoken && !mine.includes(spoken.slice(0, 2).toLowerCase());
	if (foreign) return first(full);
	return first(all.filter((t) => t.forced));
}

/** What is kept for a choice made by hand. */
export function subtitleChoice(track: Choice | undefined): string {
	return track ? track.lang || 'und' : OFF;
}

type Setting = 'quality' | 'audio' | 'subtitle';

export function remembered(what: Setting): string | null {
	try {
		return localStorage.getItem(`reel-${what}`);
	} catch {
		return null;
	}
}

export function remember(what: Setting, value: string | null): void {
	try {
		if (value === null) localStorage.removeItem(`reel-${what}`);
		else localStorage.setItem(`reel-${what}`, value);
	} catch {
		void 0;
	}
}

/** What tells episodes apart, without what they all share. */
export function episodeLabels(names: string[]): string[] {
	const bare = names.map((n) =>
		n
			.split('/')
			.pop()!
			.replace(/\.[a-z0-9]{2,4}$/i, ''),
	);
	if (bare.length < 2) return bare;
	const first = bare[0];
	let head = 0;
	while (head < first.length && bare.every((b) => b[head] === first[head])) {
		head++;
	}
	// Back to the start of the word or number that differs.
	while (head > 0 && /[\p{L}\p{N}]/u.test(first[head - 1])) head--;
	return bare.map((b) => b.slice(head) || b);
}

/** Subtitle timing is kept for the file and track it was set for. */
export function savedShift(file: string, track: string): number {
	try {
		const n = Number(localStorage.getItem(`reel-shift:${file}:${track}`));
		return Number.isFinite(n) ? addShift(0, n) : 0;
	} catch {
		return 0;
	}
}

export function saveShift(file: string, track: string, secs: number): void {
	try {
		const key = `reel-shift:${file}:${track}`;
		if (secs === 0) localStorage.removeItem(key);
		else localStorage.setItem(key, String(secs));
	} catch {
		void 0;
	}
}
