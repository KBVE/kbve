import { renderLlmsIndex } from '@kbve/astro/llms';
import type { APIContext } from 'astro';
import { publishedStories, storyPath } from '../lib/stories';
import { kindName, sections, topics } from '../lib/topics';
import { t } from '../lib/i18n';

export async function GET(context: APIContext) {
	const url = (path: string) => new URL(path, context.site).href;
	const stories = await publishedStories();
	const spanish = await publishedStories('es');
	const body = renderLlmsIndex({
		title: 'CityVote',
		summary: t('en', 'site.description'),
		about: [t('en', 'feed.llms_about')],
		sections: [
			{
				heading: t('en', 'feed.stories'),
				links: stories.map((s) => ({
					title: s.data.kind === 'news' ? s.data.title : `${kindName(s.data.kind)}: ${s.data.title}`,
					url: url(storyPath(s)),
					description: s.data.summary ?? s.data.description,
				})),
			},
			{ heading: t('en', 'feed.topics'), links: topics().map((x) => ({ title: x.name, url: url(`/topics/${x.slug}/`), description: x.line })) },
			{ heading: t('en', 'feed.sections'), links: sections().map((s) => ({ title: s.name, url: url(`/${s.kind}/`), description: s.line })) },
			...(spanish.length
				? [{ heading: t('en', 'feed.spanish'), links: spanish.map((s) => ({ title: s.data.title, url: url(storyPath(s)), description: s.data.summary ?? s.data.description })) }]
				: []),
		],
		optional: [
			{ title: t('en', 'feed.about'), url: url('/about/'), description: t('en', 'feed.about_line') },
			{ title: t('en', 'support.head'), url: url('/support/'), description: t('en', 'support.description') },
			{ title: t('en', 'archive.head'), url: url('/stories/'), description: t('en', 'archive.description') },
			{ title: t('en', 'corrections.head'), url: url('/corrections/'), description: t('en', 'corrections.description') },
			{ title: t('en', 'policy.head'), url: url('/standards/'), description: t('en', 'policy.description') },
			{ title: t('en', 'people.head'), url: url('/people/'), description: t('en', 'people.description') },
			{ title: 'RSS', url: url('/rss.xml') },
			{ title: t('en', 'feed.legal'), url: 'https://kbve.com/legal/' },
		],
	});
	return new Response(body, { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
}
