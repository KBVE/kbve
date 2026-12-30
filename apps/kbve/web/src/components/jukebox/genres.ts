import { getCollection } from 'astro:content';
import type { Genre } from './queue';

export async function loadGenres(): Promise<Genre[]> {
	return (await getCollection('docs'))
		.filter(
			(e) => e.id.startsWith('media/music/') && e.id !== 'media/music/index',
		)
		.sort(
			(a, b) =>
				(a.data.sidebar?.order ?? 9999) - (b.data.sidebar?.order ?? 9999),
		)
		.map((e) => ({
			slug: e.id.replace('media/music/', ''),
			title: e.data.title,
			tracks: [
				...(e.data['yt-tracks'] ?? []),
				...(e.data['yt-sets'] ?? []),
			].map((t) => ({ source: 'youtube' as const, ...t })),
		}))
		.filter((g) => g.tracks.length > 0);
}
