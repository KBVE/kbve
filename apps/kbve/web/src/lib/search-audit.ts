import { readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { parseFrontmatter } from '@astrojs/markdown-remark';
import { collectRoutes, routeKey } from '@kbve/astro/sitemap/routes';
import { EXTERNAL_DOCS_ROOTS } from './external-docs.mjs';
import { isNoindexPath } from './noindex-routes.mjs';
import { firstParagraph } from './page-description';

const SITE = 'https://kbve.com';

interface JsonLd {
	disable?: boolean;
	image?: string;
	datePublished?: string;
	dateModified?: string;
	breadcrumb?: { name: string; path: string }[];
	faq?: { question: string; answer: string }[];
}

export interface PageMeta {
	title?: string;
	description?: string;
	canonical?: string;
	noindex?: boolean;
	osrs?: { canonical?: string };
	article?: { seo?: { canonical?: string; noindex?: boolean } };
	jsonld?: JsonLd;
}

export interface SourcePage {
	meta: PageMeta;
	body?: string;
	/** False for an .astro page, whose head is not in frontmatter. */
	audited?: boolean;
}

export type SourcePages = Map<string, SourcePage>;

/** Every page with a fixed address, by route without its trailing slash. */
export function loadPages(appDir: string): SourcePages {
	const pages: SourcePages = new Map();
	const routes = collectRoutes({
		appDir,
		extraRoots: EXTERNAL_DOCS_ROOTS,
	}) as Map<string, string>;
	for (const [route, file] of routes) {
		if (!/\.mdx?$/.test(file)) {
			pages.set(route, { meta: {}, audited: false });
			continue;
		}
		const { frontmatter, content } = parseFrontmatter(
			readFileSync(file, 'utf8'),
		);
		pages.set(route, { meta: frontmatter as PageMeta, body: content });
	}
	return pages;
}

// The order Head.astro reads them in.
const canonicalOf = (meta: PageMeta): string | undefined =>
	meta.osrs?.canonical ?? meta.canonical ?? meta.article?.seo?.canonical;

const indexable = (route: string, meta: PageMeta): boolean =>
	!isNoindexPath(route) &&
	meta.noindex !== true &&
	meta.article?.seo?.noindex !== true;

const descriptionOf = ({ meta, body }: SourcePage): string | undefined =>
	meta.description?.trim() || firstParagraph(body);

function canonicalProblem(
	pages: SourcePages,
	target: string,
): string | undefined {
	if (!URL.canParse(target))
		return `canonical is not an absolute URL: ${target}`;
	const url = new URL(target);
	if (
		url.origin !== SITE ||
		!url.pathname.endsWith('/') ||
		url.search ||
		url.hash
	)
		return `canonical is not a ${SITE}/.../ address: ${target}`;
	const route = routeKey(url.pathname);
	const page = pages.get(route);
	if (!page) return `canonical names no page: ${target}`;
	if (!indexable(route, page.meta))
		return `canonical names a noindex page: ${target}`;
	const next = canonicalOf(page.meta);
	if (next && next !== target)
		return `canonical names a page that points on to ${next}`;
	return undefined;
}

function jsonLdProblems(
	pages: SourcePages,
	route: string,
	ld: JsonLd,
): string[] {
	const out: string[] = [];
	if (ld.image && !ld.image.startsWith('https://'))
		out.push(`jsonld image is not an https URL: ${ld.image}`);
	for (const key of ['datePublished', 'dateModified'] as const) {
		const date = ld[key];
		if (date && Number.isNaN(Date.parse(date)))
			out.push(`jsonld ${key} is not a date: ${date}`);
	}
	const crumbs = ld.breadcrumb ?? [];
	for (const { name, path } of crumbs) {
		if (!name.trim()) out.push(`jsonld breadcrumb ${path} has no name`);
		if (!path.endsWith('/') || !pages.has(routeKey(path)))
			out.push(`jsonld breadcrumb names no page: ${path}`);
	}
	const last = crumbs.at(-1);
	if (last && routeKey(last.path) !== route)
		out.push(`jsonld breadcrumb ends at ${last.path}, not this page`);
	const asked = new Set<string>();
	for (const { question, answer } of ld.faq ?? []) {
		if (!question.trim() || !answer.trim())
			out.push('jsonld faq has an empty question or answer');
		if (asked.has(question)) out.push(`jsonld faq asks twice: ${question}`);
		asked.add(question);
	}
	return out;
}

/** The sorted routes of each set of indexable pages in one directory that read the same. */
function sharing(
	pages: SourcePages,
	read: (page: SourcePage) => string | undefined,
): string[] {
	const seen = new Map<string, string[]>();
	for (const [route, page] of pages) {
		const text = read(page);
		if (page.audited === false || !text || !indexable(route, page.meta))
			continue;
		const canonical = canonicalOf(page.meta);
		if (
			canonical &&
			URL.canParse(canonical) &&
			routeKey(new URL(canonical).pathname) !== route
		)
			continue;
		const key = `${dirname(route)}\n${text}`;
		seen.set(key, [...(seen.get(key) ?? []), route]);
	}
	return [...seen.values()]
		.filter((routes) => routes.length > 1)
		.map((routes) => routes.sort().join(' '));
}

/** What would cost a page its place in search results, one line each. */
export function auditPages(pages: SourcePages): string[] {
	const out: string[] = [];
	for (const [route, page] of pages) {
		const { meta } = page;
		if (page.audited === false || !indexable(route, meta)) continue;
		const say = (problem: string) => out.push(`${route}: ${problem}`);
		if (!meta.title?.trim()) say('no title');
		if (!descriptionOf(page)) say('no description, and no opening prose');
		const canonical = canonicalOf(meta);
		const problem = canonical && canonicalProblem(pages, canonical);
		if (problem) say(problem);
		if (meta.jsonld && !meta.jsonld.disable)
			jsonLdProblems(pages, route, meta.jsonld).forEach(say);
	}
	for (const routes of sharing(pages, (p) => p.meta.title?.trim()))
		out.push(`${routes}: one title between them`);
	for (const routes of sharing(pages, descriptionOf))
		out.push(`${routes}: one description between them`);
	return out;
}
