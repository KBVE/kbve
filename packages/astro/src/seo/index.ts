import {
	org,
	website,
	webPage,
	article,
	breadcrumbs,
	itemList,
	faqPage,
	softwareSourceCode,
	ref,
	type SchemaNode,
	type WebPageInput,
	type Crumb,
	type ListEntry,
	type FaqEntry,
	type SoftwareSourceCodeInput,
	type OrgPolicies,
} from './schema.js';
import { ARTICLE_TYPE, articleImage } from './article.js';
import { byline } from './byline.js';
import type { Article } from '@kbve/proto/article-schema';

export * from './schema.js';
export * from './article.js';
export * from './byline.js';

export interface SeoSiteConfig {
	siteUrl: string;
	name: string;
	logo?: string;
	logoWidth?: number;
	logoHeight?: number;
	description?: string;
	alternateName?: string | string[];
	legalName?: string;
	/** WebSite-level alternate names — the strongest Google site-name signal. */
	siteAlternateName?: string | string[];
	foundingDate?: string;
	email?: string;
	contactType?: string;
	brand?: string;
	inLanguage?: string;
	sameAs?: string[];
	policies?: OrgPolicies;
}

export interface PageInput {
	pathname: string;
	title: string;
	description?: string;
	type?: 'WebPage' | 'Article';
	image?: string;
	datePublished?: string;
	dateModified?: string;
	keywords?: string[];
	breadcrumb?: Crumb[];
	faq?: FaqEntry[];
	software?: Omit<SoftwareSourceCodeInput, 'url'>;
	extra?: SchemaNode[];
	/**
	 * An article's frontmatter. When given, the page is that article: its
	 * kind, bylines, image, dates, sources and FAQ fill whatever above is unset.
	 */
	article?: Article;
	/** The article's section, as the site names it (a topic, Opinion, Satire). */
	section?: string;
}

export interface Seo {
	config: SeoSiteConfig;
	org: SchemaNode;
	website: SchemaNode;
	url(path: string): string;
	webPage(
		i: Omit<WebPageInput, 'isPartOf'> & {
			isPartOf?: WebPageInput['isPartOf'];
		},
	): SchemaNode;
	breadcrumbs(crumbs: Crumb[], id?: string): SchemaNode;
	itemList(
		entries: ListEntry[],
		opts?: { id?: string; name?: string; description?: string },
	): SchemaNode;
	graph(...nodes: SchemaNode[]): SchemaNode[];
	page(i: PageInput): SchemaNode[];
}

const humanize = (segment: string): string =>
	segment.replace(/[-_]+/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());

const autoCrumbs = (siteName: string, pathname: string): Crumb[] => {
	const segs = pathname.split('/').filter(Boolean);
	const crumbs: Crumb[] = [[siteName, '/']];
	let acc = '';
	for (const seg of segs) {
		acc += `/${seg}`;
		crumbs.push([humanize(seg), `${acc}/`]);
	}
	return crumbs;
};

const trim = (url: string): string => url.replace(/\/+$/, '');

const abs = (siteUrl: string, path: string): string =>
	/^https?:\/\//.test(path)
		? path
		: `${trim(siteUrl)}/${path.replace(/^\/+/, '')}`;

export const createSeo = (config: SeoSiteConfig): Seo => {
	const orgNode = org({
		url: config.siteUrl,
		name: config.name,
		logo: config.logo,
		logoWidth: config.logoWidth,
		logoHeight: config.logoHeight,
		description: config.description,
		alternateName: config.alternateName,
		legalName: config.legalName,
		foundingDate: config.foundingDate,
		email: config.email,
		contactType: config.contactType,
		brand: config.brand,
		sameAs: config.sameAs,
		policies: config.policies,
	});
	const siteNode = website({
		url: config.siteUrl,
		name: config.name,
		alternateName: config.siteAlternateName,
		description: config.description,
		inLanguage: config.inLanguage,
		publisher: orgNode,
	});

	return {
		config,
		org: orgNode,
		website: siteNode,
		url: (path) => abs(config.siteUrl, path),
		webPage: (i) =>
			webPage({
				...i,
				isPartOf: i.isPartOf ?? siteNode,
			}),
		breadcrumbs: (crumbs, id) => breadcrumbs(config.siteUrl, crumbs, id),
		itemList: (entries, opts) => itemList(config.siteUrl, entries, opts),
		graph: (...nodes) => [orgNode, siteNode, ...nodes],
		page: (i) => {
			const pageUrl = abs(config.siteUrl, i.pathname);
			const crumbId = `${pageUrl}#breadcrumb`;
			const trail = i.breadcrumb ?? autoCrumbs(config.name, i.pathname);
			const crumb = breadcrumbs(config.siteUrl, trail, crumbId);
			const a = i.article;
			if (a) {
				const pageArticle = article({
					url: pageUrl,
					type: ARTICLE_TYPE[a.kind ?? 'essay'],
					headline: a.title,
					description: a.summary ?? a.description,
					image: a.image ? articleImage(a.image).src : (i.image ?? config.logo),
					datePublished: a.published.toISOString(),
					dateModified: (a.updated ?? a.published).toISOString(),
					keywords: i.keywords ?? a.topics,
					// A byline in the site's own name is the organisation, not a person.
					authors: a.authors?.map((b) =>
						b.name === config.name
							? ref(orgNode)
							: { '@type': 'Person', ...byline(b.name, b.url) },
					),
					publisher: orgNode,
					isPartOf: siteNode,
					breadcrumb: crumbId,
					inLanguage: config.inLanguage,
					articleSection: i.section,
					citation: a.sources?.map((x) => ({ name: x.title, url: x.url })),
					isAccessibleForFree: true,
				});
				const nodes: SchemaNode[] = [orgNode, siteNode, pageArticle, crumb];
				const faq = i.faq ?? a.faq;
				if (faq?.length) nodes.push(faqPage(faq, `${pageUrl}#faq`));
				if (i.extra?.length) nodes.push(...i.extra);
				return nodes;
			}
			const primary =
				i.type === 'Article'
					? article({
							url: pageUrl,
							headline: i.title,
							description: i.description,
							image: i.image ?? config.logo,
							datePublished: i.datePublished,
							dateModified: i.dateModified,
							keywords: i.keywords,
							inLanguage: config.inLanguage,
							publisher: orgNode,
							isPartOf: siteNode,
							breadcrumb: crumbId,
						})
					: webPage({
							url: pageUrl,
							name: i.title,
							description: i.description,
							image: i.image,
							primaryImageOfPage: i.image ?? config.logo,
							keywords: i.keywords,
							inLanguage: config.inLanguage,
							isPartOf: siteNode,
							breadcrumb: crumbId,
							dateModified: i.dateModified,
						});
			const nodes: SchemaNode[] = [orgNode, siteNode, primary, crumb];
			if (i.faq?.length) nodes.push(faqPage(i.faq, `${pageUrl}#faq`));
			if (i.software) {
				nodes.push(softwareSourceCode({ url: pageUrl, ...i.software }));
			}
			if (i.extra?.length) nodes.push(...i.extra);
			return nodes;
		},
	};
};
