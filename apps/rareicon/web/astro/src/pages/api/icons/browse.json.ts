import type { APIRoute } from 'astro';
import { getCollection } from 'astro:content';
import { collectTermSummaries } from '@/lib/icons/terms';
import { json } from '@/lib/api/json';

export const prerender = true;

/**
 * The catalog as the browser on /icons/ needs it: every field its search reads
 * plus the thumbnail it paints, which `/api/icons.json` deliberately does not
 * carry (that one is the documented public shape and stays stable).
 *
 * This exists because the page used to ship the same data inside an island's
 * `props` attribute -- 2.3MB of HTML-escaped JSON, where every quote cost six
 * bytes, parsed by the HTML parser before anything could paint. Fetched, it is
 * a JSON file the server precompresses and the browser asks for once.
 */
export const GET: APIRoute = async () => {
	const docs = await getCollection('docs');
	const terms = collectTermSummaries(docs);

	return json({ count: terms.length, terms });
};
