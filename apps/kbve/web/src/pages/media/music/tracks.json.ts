import { loadGenres } from '@/components/jukebox/genres';

export async function GET() {
	return new Response(JSON.stringify(await loadGenres()), {
		headers: { 'Content-Type': 'application/json' },
	});
}
