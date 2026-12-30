// What each kind of page tells a search engine and a link preview, beyond what
// Starlight derives from title and description on its own.

import {
	GAME_ID,
	KEY_ART,
	SOCIAL_CARD,
	ORG,
	ORG_ID,
	PAGE_IMAGES,
	SITE,
	SITE_ID,
	WEBSITE,
	videoGame,
	type SeoImage,
} from './facts';
import { iconDescription, iconJsonLd, iconTitle, type IconTermData } from './icon';

export interface PageInput {
	slug: string;
	data: IconTermData & { title?: string; description?: string };
	canonical: string;
	/** The term's primary category page, when one exists. */
	category?: { name: string; url: string };
	/** Set when another term shares this term's name. */
	qualifier?: string;
	/** Number of icon terms, for the catalog index. */
	termCount?: number;
}

export interface SeoPlan {
	/** Full <title>, suffix included. */
	title?: string;
	/** og:/twitter: title, without the site suffix. */
	socialTitle?: string;
	description?: string;
	image?: SeoImage;
	noindex?: boolean;
	/** A page with no URL of its own (404) names none as canonical. */
	noCanonical?: boolean;
	jsonLd: Record<string, unknown>[];
}

// Neither section has an index page, so a breadcrumb's middle step is the page
// the sidebar opens the section with.
const SECTION_HOME: Record<string, { name: string; slug: string }> = {
	game: { name: 'Game', slug: 'game/overview' },
	guides: { name: 'Getting started', slug: 'guides/introduction' },
};

export function withSuffix(title: string): string {
	return /rareicon/i.test(title) ? title : `${title} | RareIcon`;
}

function breadcrumbs(items: Array<{ name: string; item: string }>) {
	return {
		'@type': 'BreadcrumbList',
		itemListElement: items.map((c, i) => ({
			'@type': 'ListItem',
			position: i + 1,
			...c,
		})),
	};
}

function webPage(input: PageInput, extra: Record<string, unknown> = {}) {
	return {
		'@type': 'WebPage',
		'@id': input.canonical,
		url: input.canonical,
		name: input.data.title,
		description: input.data.description,
		isPartOf: { '@id': SITE_ID },
		...extra,
	};
}

export function isIconTerm(slug: string, data: IconTermData): boolean {
	return (
		slug.startsWith('icons/') &&
		!slug.startsWith('icons/category/') &&
		slug !== 'icons/index' &&
		slug !== 'icons' &&
		Boolean(data.ref) &&
		Array.isArray(data.icons)
	);
}

export function planPage(input: PageInput): SeoPlan {
	const { slug, data, canonical } = input;
	const title = data.title ?? 'RareIcon';
	const base = [ORG, WEBSITE];

	if (slug === '' || slug === 'index') {
		const t = 'RareIcon: a pixel-art fantasy RPG that keeps its own hours';
		return {
			title: t,
			image: SOCIAL_CARD,
			jsonLd: [...base, videoGame(data.description)],
		};
	}

	if (slug === '404') {
		return { noindex: true, noCanonical: true, jsonLd: [] };
	}

	if (slug.startsWith('auth/')) {
		return { noindex: true, jsonLd: [] };
	}

	if (slug === 'steam') {
		return {
			title: withSuffix(title),
			image: KEY_ART,
			jsonLd: [
				...base,
				videoGame(data.description),
				webPage(input, { about: { '@id': GAME_ID } }),
			],
		};
	}

	if (slug === 'press') {
		return {
			title: 'RareIcon press kit: fact sheet, key art and captures',
			image: KEY_ART,
			jsonLd: [
				...base,
				webPage(input, {
					about: { '@id': GAME_ID },
					primaryImageOfPage: KEY_ART.src,
				}),
			],
		};
	}

	const section = slug.split('/')[0];

	if (section in SECTION_HOME) {
		const image = PAGE_IMAGES[slug];
		const home = SECTION_HOME[section];
		const crumbs = [{ name: 'RareIcon', item: `${SITE}/` }];
		if (home.slug !== slug) {
			crumbs.push({ name: home.name, item: `${SITE}/${home.slug}/` });
		}
		crumbs.push({ name: title, item: canonical });
		return {
			title: withSuffix(title),
			image,
			jsonLd: [
				breadcrumbs(crumbs),
				webPage(input, {
					about: { '@id': GAME_ID },
					...(image ? { primaryImageOfPage: image.src } : {}),
				}),
			],
		};
	}

	if (slug === 'icons/index' || slug === 'icons') {
		const count = input.termCount;
		const t = count
			? `Icon library: ${count} free SVG icons`
			: 'Icon library: free SVG icons';
		return {
			title: withSuffix(t),
			socialTitle: t,
			jsonLd: [
				breadcrumbs([
					{ name: 'RareIcon', item: `${SITE}/` },
					{ name: 'Icons', item: `${SITE}/icons/` },
				]),
				{
					'@type': 'CollectionPage',
					'@id': canonical,
					name: 'RareIcon icon library',
					description: data.description,
					url: canonical,
					...(count ? { numberOfItems: count } : {}),
					isPartOf: { '@id': SITE_ID },
					publisher: { '@id': ORG_ID },
				},
			],
		};
	}

	if (slug.startsWith('icons/category/')) {
		const t = `${title} icons: free SVG`;
		const desc = data.description
			? `${data.description.trim()} Free SVG icons under open licenses, from the RareIcon catalog.`
			: undefined;
		return {
			title: withSuffix(t),
			socialTitle: t,
			description: desc,
			jsonLd: [
				breadcrumbs([
					{ name: 'RareIcon', item: `${SITE}/` },
					{ name: 'Icons', item: `${SITE}/icons/` },
					{ name: title, item: canonical },
				]),
				{
					'@type': 'CollectionPage',
					'@id': canonical,
					name: `${title} icons`,
					description: data.description,
					url: canonical,
					isPartOf: { '@id': SITE_ID },
				},
			],
		};
	}

	if (isIconTerm(slug, data)) {
		const t = iconTitle(data, input.qualifier);
		return {
			title: withSuffix(t),
			socialTitle: t,
			description: iconDescription(data),
			jsonLd: iconJsonLd(data, canonical, input.category),
		};
	}

	return { title: withSuffix(title), jsonLd: [] };
}
