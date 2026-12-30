/** Where a track plays from: a YouTube video, or a file reel has fetched (`torrent/index`). */
export type Source = 'youtube' | 'reel';

export interface Track {
	source: Source;
	id: string;
	title: string;
}

export interface Genre {
	slug: string;
	title: string;
	tracks: Track[];
}

export interface Place {
	genre: number;
	track: number;
}

export function find(genres: Genre[], id: string | null): Place | null {
	if (!id) return null;
	for (let g = 0; g < genres.length; g++) {
		const t = genres[g].tracks.findIndex((x) => x.id === id);
		if (t >= 0) return { genre: g, track: t };
	}
	return null;
}

/** The track a `?yt=` link names, or the first of the first genre. */
export function start(genres: Genre[], link: string | null): Place {
	return find(genres, link) ?? { genre: 0, track: 0 };
}

/** One step through a genre, round its end either way. */
export function step(genres: Genre[], at: Place, by: 1 | -1): Place {
	const n = genres[at.genre]?.tracks.length ?? 0;
	if (!n) return at;
	return { genre: at.genre, track: (at.track + by + n) % n };
}

export function trackAt(genres: Genre[], at: Place): Track | undefined {
	return genres[at.genre]?.tracks[at.track];
}

export function clock(s: number): string {
	if (!s || !isFinite(s) || s < 0) return '0:00';
	const h = Math.floor(s / 3600);
	const m = Math.floor((s % 3600) / 60);
	const sec = String(Math.floor(s % 60)).padStart(2, '0');
	return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`;
}
