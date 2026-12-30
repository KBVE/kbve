import { t, type Lang } from './i18n';

export interface Topic {
	slug: string;
	name: string;
	line: string;
}

export const TOPIC_SLUGS = ['elections', 'government', 'economy', 'cities', 'justice', 'health', 'education', 'science', 'world'] as const;

export const topics = (l: Lang = 'en'): Topic[] =>
	TOPIC_SLUGS.map((slug) => ({ slug, name: t(l, `topics.${slug}.name`), line: t(l, `topics.${slug}.line`) }));

export const TOPICS = topics('en');

export const topicBySlug = (slug: string, l: Lang = 'en') => topics(l).find((x) => x.slug === slug);

// News carries no label; the others always do, and satire never enters a topic's feed.
export type Kind = 'news' | 'opinion' | 'satire';

export const kindName = (k: Kind, l: Lang = 'en') => t(l, `kind.${k}`);

export const sections = (l: Lang = 'en') =>
	(['opinion', 'satire'] as const).map((kind) => ({ kind, name: t(l, `sections.${kind}.name`), line: t(l, `sections.${kind}.line`) }));

export type Section = ReturnType<typeof sections>[number];
