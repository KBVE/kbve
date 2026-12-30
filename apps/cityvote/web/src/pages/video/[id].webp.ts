import type { APIRoute, GetStaticPaths } from 'astro';
import { LANGS } from '../../lib/i18n';
import { publishedStories } from '../../lib/stories';
import { thumbnail, videosIn } from '../../lib/video';

export const getStaticPaths = (async () => {
	const stories = (await Promise.all(LANGS.map((l) => publishedStories(l)))).flat();
	return [...new Set(stories.flatMap((s) => videosIn(s.body ?? '')))].map((id) => ({ params: { id } }));
}) satisfies GetStaticPaths;

export const GET: APIRoute = async ({ params }) => new Response(await thumbnail(params.id!), { headers: { 'content-type': 'image/webp' } });
