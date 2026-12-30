import type { APIContext } from 'astro';
import { publishedStories, storyLang, storyPath } from '../lib/stories';
import { LANGS } from '../lib/i18n';

const esc = (t: string) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

// Google News reads only what ran in the last two days; satire is never offered as news.
const WINDOW = 2 * 24 * 60 * 60 * 1000;

export async function GET(context: APIContext) {
	const since = Date.now() - WINDOW;
	const items = (await Promise.all(LANGS.map((l) => publishedStories(l))))
		.flat()
		.filter((s) => s.data.kind !== 'satire' && s.data.published.getTime() >= since)
		.map(
			(s) => `<url><loc>${new URL(storyPath(s), context.site).href}</loc><news:news><news:publication><news:name>CityVote</news:name><news:language>${storyLang(s)}</news:language></news:publication><news:publication_date>${s.data.published.toISOString()}</news:publication_date><news:title>${esc(s.data.title)}</news:title></news:news></url>`,
		);
	const body = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:news="http://www.google.com/schemas/sitemap-news/0.9">${items.join('')}</urlset>\n`;
	return new Response(body, { headers: { 'Content-Type': 'application/xml; charset=utf-8' } });
}
