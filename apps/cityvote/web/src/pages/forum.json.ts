import type { APIContext } from 'astro';
import { MAX_LISTED } from '@kbve/astro/forum';
import { storyThread } from '../lib/forum';
import { publishedStories } from '../lib/stories';

// What the forum makes threads from. It reads the live site, so a thread is never
// made for a story that has not run.
export async function GET(context: APIContext) {
	const threads = (await publishedStories()).map((s) => storyThread(s, context.site!)).filter((t) => t !== undefined).slice(0, MAX_LISTED);
	return Response.json({ threads });
}
