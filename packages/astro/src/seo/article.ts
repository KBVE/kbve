import type {
	Article,
	ArticleKindValue,
	Image,
} from '@kbve/proto/article-schema';

// Search reads OpinionNewsArticle and SatiricalArticle as their own kinds, so
// satire is never offered up as a news result and an opinion never as reporting.
export const ARTICLE_TYPE: Record<ArticleKindValue, string> = {
	news: 'NewsArticle',
	opinion: 'OpinionNewsArticle',
	satire: 'SatiricalArticle',
	essay: 'Article',
	guide: 'Article',
	reference: 'Article',
	journal: 'BlogPosting',
};

/** Where `cdn:` image addresses are served from; PUBLIC_KBVE_CDN moves it at build time. */
export const KBVE_CDN = (
	(globalThis as { process?: { env?: Record<string, string | undefined> } })
		.process?.env?.PUBLIC_KBVE_CDN || 'https://cdn.kbve.com/assets'
).replace(/\/+$/, '');

/** Resolves `cdn:site/photo.jpg` against KBVE_CDN; any other address is left alone. */
export const cdnUrl = (src: string): string =>
	src.startsWith('cdn:')
		? `${KBVE_CDN}/${src.slice('cdn:'.length).replace(/^\/+/, '')}`
		: src;

const UNSPLASH_WIDTHS = [960, 1440, 1920, 2560];

// An Unsplash id is the photo-... part of an images.unsplash.com address; the
// short id on an unsplash.com/photos page only resolves through their API.
const unsplash = (id: string, w: number) =>
	`https://images.unsplash.com/${id}?w=${w}&q=70&auto=format&fit=crop`;

// Wikimedia serves a thumb address at its own standard widths only; any other
// width answers 400.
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

/** The head tags an article page states, with its `seo:` overrides applied. */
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
