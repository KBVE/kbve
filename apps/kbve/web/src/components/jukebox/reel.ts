import type { Genre, Track } from './queue';

const AUDIO = /^audio\//;

/** What reel holds that a jukebox can play: the audio of every finished fetch, for staff. */
export async function loadReelGenre(): Promise<Genre | null> {
	const svc = await import('../media/reelService');
	const list = await svc.listTorrents();
	const done = list.filter((t) => t.state === 'Seeding');
	const listings = await Promise.allSettled(
		done.map((t) => svc.fetchReelFiles(t.id)),
	);
	const tracks: Track[] = listings.flatMap((r) =>
		r.status === 'fulfilled'
			? r.value.files
					.filter((f) => AUDIO.test(f.content_type))
					.map((f) => ({
						source: 'reel' as const,
						id: `${r.value.id}/${f.index}`,
						title: fileTitle(f.name),
					}))
			: [],
	);
	return tracks.length ? { slug: 'reel', title: 'From Reel', tracks } : null;
}

/** `Album/01 - Song.flac` reads as `Song`. */
export function fileTitle(name: string): string {
	const base = name.split('/').pop() ?? name;
	return (
		base
			.replace(/\.[a-z0-9]{2,4}$/i, '')
			.replace(/^\d{1,3}[\s._-]+(-\s*)?/, '')
			.replace(/_/g, ' ')
			.trim() || base
	);
}

/** A playable URL for `torrent/index`, carrying a fresh media token. */
export async function reelUrl(id: string): Promise<string> {
	const [torrent, index] = id.split('/');
	const svc = await import('../media/reelService');
	const minted = await svc.mediaToken();
	if (!minted.token) throw new Error(minted.message || 'sign in to play');
	return svc.mediaUrl(torrent, `/files/${index}`, minted.token);
}
