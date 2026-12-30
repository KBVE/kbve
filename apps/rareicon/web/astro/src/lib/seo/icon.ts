// Search titles and structured data for an icon term, derived from the term's
// own frontmatter. The 1254 MDX pages are written for people browsing; what a
// result page needs to tell apart (styles, licence) is already in their data,
// so it is read here rather than restated in every file.

import { SITE, ORG_ID, SITE_ID } from './facts';
import { relicsByVariant } from '../facts';

export interface IconLicense {
	license?: string;
	attribution_line?: string;
	author?: string;
	source_url?: string;
}

export interface IconTermData {
	ref?: string;
	name?: string;
	title?: string;
	description?: string;
	primary_category?: string;
	tags?: string[];
	search?: { keywords?: string[] };
	default_license?: IconLicense;
	icons?: Array<{ ref?: string; style?: string }>;
}

interface LicenseInfo {
	label: string;
	url: string;
}

const MAX_DESCRIPTION = 160;

export function licenseInfo(l: IconLicense | undefined): LicenseInfo | undefined {
	switch (l?.license) {
		case 'cc0':
			return {
				label: 'CC0',
				url: 'https://creativecommons.org/publicdomain/zero/1.0/',
			};
		case 'mit':
			return { label: 'MIT', url: 'https://opensource.org/license/mit' };
		case 'isc':
			return { label: 'ISC', url: 'https://opensource.org/license/isc-license-txt' };
		case 'apache_2':
			return {
				label: 'Apache 2.0',
				url: 'https://www.apache.org/licenses/LICENSE-2.0',
			};
		case 'cc_by': {
			// Game Icons is 3.0 and Solar 4.0; the pack's attribution line is the
			// only place the version is recorded.
			const version =
				l.attribution_line?.match(/CC BY (\d\.\d)/)?.[1] ?? '4.0';
			return {
				label: `CC BY ${version}`,
				url: `https://creativecommons.org/licenses/by/${version}/`,
			};
		}
		default:
			return undefined;
	}
}

export function iconStyles(data: IconTermData): string[] {
	const seen = new Set<string>();
	for (const icon of data.icons ?? []) if (icon.style) seen.add(icon.style);
	return [...seen];
}

function styleWords(styles: string[]): string {
	if (styles.length === 0) return '';
	if (styles.length === 1) return styles[0];
	return `${styles.slice(0, -1).join(', ')} and ${styles.at(-1)}`;
}

function termName(data: IconTermData): string {
	return data.name ?? data.title?.replace(/ Icon$/, '') ?? data.ref ?? 'Icon';
}

/**
 * "Sword icon: free outline and filled SVG, CC0". `qualifier` separates two
 * terms that share a name (Flask the framework, flask the vessel).
 */
export function iconTitle(data: IconTermData, qualifier?: string): string {
	const name = qualifier ? `${termName(data)} (${qualifier})` : termName(data);
	const styles = styleWords(iconStyles(data));
	const license = licenseInfo(data.default_license);
	const what = styles ? `free ${styles} SVG` : 'free SVG';
	return `${name} icon: ${what}${license ? `, ${license.label}` : ''}`;
}

const RELIC = ' A relic in RareIcon.';

const hasRelic = (data: IconTermData): boolean =>
	(data.icons ?? []).some((i) => relicsByVariant.has(`${data.ref}/${i.ref}`));

// A relic term says so only where it still fits a search result.
export function iconDescription(data: IconTermData): string | undefined {
	const said = describe(data);
	return said && hasRelic(data) && (said + RELIC).length <= MAX_DESCRIPTION ? said + RELIC : said;
}

function describe(data: IconTermData): string | undefined {
	const base = data.description?.trim();
	if (!base) return undefined;
	const license = licenseInfo(data.default_license);
	const credit = data.default_license?.author;
	const tails = [
		license && credit ? ` Free SVG, ${license.label}, by ${credit}.` : '',
		license ? ` Free SVG, ${license.label}.` : '',
		' Free SVG.',
	];
	const sep = /[.!?]$/.test(base) ? '' : '.';
	for (const tail of tails) {
		if (tail && (base + sep + tail).length <= MAX_DESCRIPTION) {
			return base + sep + tail;
		}
	}
	return base;
}

export function iconJsonLd(
	data: IconTermData,
	canonical: string,
	category?: { name: string; url: string },
) {
	const license = licenseInfo(data.default_license);
	const l = data.default_license;
	const keywords = [
		...new Set(
			[data.ref, ...(data.search?.keywords ?? []), ...(data.tags ?? [])]
				.filter((k): k is string => Boolean(k))
				.map((k) => k.toLowerCase()),
		),
	];
	const crumbs = [
		{ name: 'RareIcon', item: `${SITE}/` },
		{ name: 'Icons', item: `${SITE}/icons/` },
		...(category ? [{ name: category.name, item: category.url }] : []),
		{ name: termName(data), item: canonical },
	];
	return [
		{
			'@type': 'BreadcrumbList',
			itemListElement: crumbs.map((c, i) => ({
				'@type': 'ListItem',
				position: i + 1,
				...c,
			})),
		},
		{
			// CreativeWork rather than ImageObject: the glyphs are inline SVG with
			// no file URL of their own, and ImageObject without a real contentUrl
			// is one a search engine discards.
			'@type': 'CreativeWork',
			'@id': `${canonical}#icon`,
			name: `${termName(data)} icon`,
			description: data.description,
			url: canonical,
			encodingFormat: 'image/svg+xml',
			keywords: keywords.join(', '),
			license: license?.url,
			creditText: l?.attribution_line ?? l?.author,
			creator: l?.author ? { '@type': 'Organization', name: l.author } : undefined,
			isBasedOn: l?.source_url,
			isAccessibleForFree: true,
			isPartOf: { '@id': SITE_ID },
			publisher: { '@id': ORG_ID },
		},
	];
}
