import rss from '@astrojs/rss';
import { publishedStories, storyPath } from './stories';
import { bylines } from './seo';
import { kindName, topicBySlug } from './topics';
import { localPath, t, type Lang } from './i18n';

const esc = (x: string) => x.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

export async function storyFeed(l: Lang, site: URL) {
	const stories = (await publishedStories(l)).slice(0, 50);
	return rss({
		title: 'CityVote',
		description: t(l, 'site.description'),
		site: new URL(localPath(l, '/'), site).href,
		items: stories.map((s) => ({
			// A reader sees the feed line without the page around it, so the kind travels in the title.
			title: s.data.kind === 'news' ? s.data.title : `${kindName(s.data.kind, l)}: ${s.data.title}`,
			description: s.data.summary ?? s.data.description,
			pubDate: s.data.published,
			link: new URL(storyPath(s), site).href,
			// RSS author must be an email address; a byline goes in dc:creator.
			customData: `<dc:creator>${esc(bylines(s))}</dc:creator>`,
			categories: [kindName(s.data.kind, l), ...s.data.topics.map((x) => topicBySlug(x, l)?.name ?? x)],
		})),
		xmlns: { dc: 'http://purl.org/dc/elements/1.1/' },
		customData: `<language>${l}</language>`,
	});
}
