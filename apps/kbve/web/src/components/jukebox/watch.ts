/** A video watched over the music: parsing the link, the balance between the two, what was watched. */

export interface Watched {
	id: string;
	title: string;
	at: number;
}

const ID = /^[A-Za-z0-9_-]{11}$/;
const HOSTS = /(^|\.)(youtube\.com|youtube-nocookie\.com|youtu\.be)$/;

function seconds(t: string | null): number {
	if (!t) return 0;
	if (/^\d+$/.test(t)) return Number(t);
	const m = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s)?$/.exec(t);
	return m
		? Number(m[1] ?? 0) * 3600 + Number(m[2] ?? 0) * 60 + Number(m[3] ?? 0)
		: 0;
}

/** A YouTube link of any usual shape, or a bare id, to the video and where to start. */
export function parseVideo(input: string): { id: string; at: number } | null {
	const s = input.trim();
	if (ID.test(s)) return { id: s, at: 0 };
	let url: URL;
	try {
		url = new URL(/^https?:\/\//i.test(s) ? s : `https://${s}`);
	} catch {
		return null;
	}
	if (!HOSTS.test(url.hostname)) return null;
	const parts = url.pathname.split('/').filter(Boolean);
	const id = url.hostname.endsWith('youtu.be')
		? parts[0]
		: parts[0] === 'watch'
			? url.searchParams.get('v')
			: ['embed', 'shorts', 'live', 'v'].includes(parts[0] ?? '')
				? parts[1]
				: null;
	if (!id || !ID.test(id)) return null;
	return {
		id,
		at: seconds(url.searchParams.get('t') ?? url.searchParams.get('start')),
	};
}

/** How much of the music is left under a playing video when it ducks. */
export const DUCK = 0.3;

/** `balance` runs 0 (all video) to 100 (all music); both are full at 50. */
export function mix(
	volume: number,
	balance: number,
	duck: boolean,
	watching: boolean,
): { music: number; watch: number } {
	const music = Math.min(1, balance / 50) * (duck && watching ? DUCK : 1);
	const watch = Math.min(1, (100 - balance) / 50);
	return {
		music: Math.round(volume * music),
		watch: Math.round(volume * watch),
	};
}

const KEY = 'kbve:jukebox:watched';
const KEEP = 6;

export function readWatched(): Watched[] {
	try {
		const list = JSON.parse(localStorage.getItem(KEY) ?? '[]');
		return Array.isArray(list)
			? list
					.filter((w) => w && ID.test(w.id) && typeof w.at === 'number')
					.slice(0, KEEP)
			: [];
	} catch {
		return [];
	}
}

/** Puts `w` first, keeping where each of the others was left. */
export function keepWatched(w: Watched): Watched[] {
	const list = [w, ...readWatched().filter((x) => x.id !== w.id)].slice(
		0,
		KEEP,
	);
	try {
		localStorage.setItem(KEY, JSON.stringify(list));
	} catch {}
	return list;
}

export function forgetWatched(id: string): Watched[] {
	const list = readWatched().filter((x) => x.id !== id);
	try {
		localStorage.setItem(KEY, JSON.stringify(list));
	} catch {}
	return list;
}
