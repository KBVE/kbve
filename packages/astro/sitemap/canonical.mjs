import { readFileSync } from 'node:fs';
import { collectRoutes, pathnameFor, routeKey } from './routes.mjs';

const FRONTMATTER = /^---\r?\n([\s\S]*?)\r?\n---/;
const CANONICAL = /^canonical:\s*(?:"([^"]+)"|'([^']+)'|(\S+))\s*$/m;
const NOINDEX = /^noindex:\s*true\s*(?:#.*)?$/m;

function frontmatter(file) {
	try {
		return FRONTMATTER.exec(readFileSync(file, 'utf8'))?.[1] ?? '';
	} catch {
		return '';
	}
}

/** The lines nested under a top-level `key:`, dedented to their own top level. */
function nested(yaml, key) {
	const lines = yaml.split(/\r?\n/);
	const at = lines.findIndex((line) => new RegExp(`^${key}:\\s*$`).test(line));
	if (at < 0) return '';
	const rest = lines.slice(at + 1);
	const end = rest.findIndex((line) => /^\S/.test(line));
	const block = end < 0 ? rest : rest.slice(0, end);
	const indent = /^\s*/.exec(block.find((line) => line.trim()) ?? '')[0];
	return block
		.map((line) => (line.startsWith(indent) ? line.slice(indent.length) : line))
		.join('\n');
}

/** What a page says of its own indexing, directly or in an article's `seo:`. */
function declared(file) {
	const yaml = frontmatter(file);
	const seo = nested(nested(yaml, 'article'), 'seo');
	const m = CANONICAL.exec(yaml) ?? CANONICAL.exec(seo);
	return {
		canonical: m && (m[1] ?? m[2] ?? m[3]).trim(),
		noindex: NOINDEX.test(yaml) || NOINDEX.test(seo),
	};
}

/**
 * Build a `filter` hook for @astrojs/sitemap that drops URLs whose page
 * declares a different canonical, or `noindex: true`.
 *
 * A page that points `rel=canonical` at another URL has already said it is not
 * the version to index; listing it in the sitemap asks for the opposite and
 * spends crawl budget re-discovering a duplicate. Pages stay reachable through
 * ordinary links either way — this only changes what is advertised.
 *
 * Only same-origin canonicals that resolve to a known route are treated as
 * self-referencing; anything unparseable leaves the URL in the sitemap, since
 * dropping a page is the more damaging way to be wrong.
 */
export function createCanonicalFilter(options = {}) {
	const {
		appDir,
		srcDir = 'src',
		contentCollections = { docs: '/' },
		pagesDir = 'pages',
		extraRoots = [],
		base = '/',
	} = options;

	if (!appDir) throw new Error('createCanonicalFilter: appDir is required');

	const excluded = new Set();

	try {
		const routes = collectRoutes({
			appDir,
			srcDir,
			contentCollections,
			pagesDir,
			extraRoots,
		});
		for (const [route, file] of routes) {
			const { canonical, noindex } = declared(file);
			if (noindex) {
				excluded.add(route);
				continue;
			}
			if (!canonical) continue;
			const target = canonical.startsWith('http')
				? pathnameFor(canonical, base)
				: routeKey(canonical);
			if (target && target !== route) excluded.add(route);
		}
	} catch (err) {
		console.warn(`[sitemap-canonical] scan failed (${err.message})`);
	}

	console.info(
		`[sitemap-canonical] ${excluded.size} non-canonical or noindex routes excluded`,
	);

	return function filter(url) {
		const key = pathnameFor(url, base);
		return key ? !excluded.has(key) : true;
	};
}
