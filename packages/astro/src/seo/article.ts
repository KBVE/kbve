import type {
	Article,
	ArticleKindValue,
	Image,
} from '@kbve/proto/article-schema';

export const ARTICLE_TYPE: Record<ArticleKindValue, string> = {
	news: 'NewsArticle',
	opinion: 'OpinionNewsArticle',
	satire: 'SatiricalArticle',
	essay: 'Article',
	guide: 'Article',
	reference: 'Article',
	journal: 'BlogPosting',
};

export const KBVE_CDN = (
	(globalThis as { process?: { env?: Record<string, string | undefined> } })
		.process?.env?.PUBLIC_KBVE_CDN || 'https://cdn.kbve.com/assets'
).replace(/\/+$/, '');

export const cdnUrl = (src: string): string =>
	src.startsWith('cdn:')
		? `${KBVE_CDN}/${src.slice('cdn:'.length).replace(/^\/+/, '')}`
		: src;

const UNSPLASH_WIDTHS = [960, 1440, 1920, 2560];

const unsplash = (id: string, w: number) =>
	`https://images.unsplash.com/${id}?w=${w}&q=70&auto=format&fit=crop`;

const wikimediaThumb = /\/(\d+)px-/;
const WIKIMEDIA_WIDTHS = [960, 1280, 1920];

export function articleImage(img: Pick<Image, 'unsplash' | 'src'>): {
	src: string;
	srcset?: string;
} {
	if (img.unsplash) {
		const id = img.unsplash;
		return {
			src: unsplash(id, 1920),
			srcset: UNSPLASH_WIDTHS.map((w) => `${unsplash(id, w)} ${w}w`).join(
				', ',
			),
		};
	}
	const src = cdnUrl(img.src!);
	if (wikimediaThumb.test(src)) {
		const at = (w: number) => src.replace(wikimediaThumb, `/${w}px-`);
		return {
			src: at(1920),
			srcset: WIKIMEDIA_WIDTHS.map((w) => `${at(w)} ${w}w`).join(', '),
		};
	}
	return { src };
}

export interface ArticleHead {
	title: string;
	description: string;
	image?: string;
	imageAlt?: string;
	noindex: boolean;
	canonical?: string;
	published: Date;
	modified?: Date;
	section?: string;
	tags: string[];
}

export function articleHead(
	a: Article,
	opts: { section?: string; tags?: string[] } = {},
): ArticleHead {
	const pic = a.image ? articleImage(a.image).src : undefined;
	return {
		title: a.seo?.title ?? a.title,
		description: a.seo?.description ?? a.summary ?? a.description,
		image: a.seo?.image ? cdnUrl(a.seo.image) : pic,
		imageAlt: a.seo?.image ? undefined : a.image?.alt,
		noindex: a.seo?.noindex ?? false,
		canonical: a.seo?.canonical,
		published: a.published,
		modified: a.updated,
		section: opts.section,
		tags: opts.tags ?? a.topics ?? [],
	};
}
