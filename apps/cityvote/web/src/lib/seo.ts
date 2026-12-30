import { byline, createSeo, type Crumb } from '@kbve/astro/seo';
import { localPath, t, type Lang } from './i18n';
import { kindName, topicBySlug } from './topics';
import { storyLang, storyPath, type Story } from './stories';

export const SITE_NAME = 'CityVote';

const make = (l: Lang) =>
	createSeo({
		siteUrl: 'https://cityvote.com',
		name: SITE_NAME,
		description: t(l, 'site.description'),
		inLanguage: l,
		brand: 'KBVE',
		logo: 'https://cityvote.com/icon-512.png',
		logoWidth: 512,
		logoHeight: 512,
		policies: {
			publishingPrinciples: 'https://cityvote.com/standards/',
			ethicsPolicy: 'https://cityvote.com/standards/',
			ownershipFundingInfo: 'https://cityvote.com/standards/#money',
			correctionsPolicy: 'https://cityvote.com/corrections/',
			masthead: 'https://cityvote.com/people/',
			actionableFeedbackPolicy: 'https://cityvote.com/support/',
		},
	});

const SEO = { en: make('en'), es: make('es') } as const;

export const seoFor = (l: Lang) => SEO[l];
export const seo = SEO.en;

// News files under its first topic; opinion and satire under their own section.
export function storyPlace(story: Story): { section: string; crumbs: Crumb[]; tags: string[] } {
	const d = story.data;
	const l = storyLang(story);
	const lead = topicBySlug(d.topics[0]!, l);
	const section = d.kind === 'news' ? (lead?.name ?? kindName('news', l)) : kindName(d.kind, l);
	const path = d.kind === 'news' ? `/topics/${d.topics[0]}/` : `/${d.kind}/`;
	return {
		section,
		crumbs: [[SITE_NAME, localPath(l, '/')], [section, localPath(l, path)], [d.title, storyPath(story)]],
		tags: d.topics.map((x) => topicBySlug(x, l)?.name ?? x),
	};
}

export const bylines = (story: Story) => story.data.authors.map((a) => byline(a.name, a.url).name).join(', ');
