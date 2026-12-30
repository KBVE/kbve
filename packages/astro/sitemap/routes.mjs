import { readdirSync } from 'node:fs';
import path from 'node:path';

const ROUTE_EXTENSIONS = new Set(['.astro', '.md', '.mdx', '.mdoc', '.html']);

/**
 * Trailing slashes off, without a regex. `/\/+$/` backtracks quadratically on a
 * long run of slashes, and both callers here take their input from outside this
 * module — a URL pathname and the configured base.
 */
function stripTrailingSlashes(value) {
	let end = value.length;
	while (end > 0 && value.charCodeAt(end - 1) === 47) end -= 1;
	return end === value.length ? value : value.slice(0, end);
}

export function routeKey(pathname) {
	const trimmed = stripTrailingSlashes(pathname);
	return trimmed === '' ? '/' : trimmed;
}

export function walk(dir, out = []) {
	let entries;
	try {
		entries = readdirSync(dir, { withFileTypes: true });
	} catch {
		return out;
	}
	for (const entry of entries) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) walk(full, out);
		else if (entry.isFile()) out.push(full);
	}
	return out;
}

/**
 * Route for a source file, relative to the directory that owns its routes.
 * `index` collapses to its parent. Dynamic segments cannot be resolved back to
 * a single URL, so those files are skipped rather than guessed at.
 */
export function routeFor(baseDir, file, prefix) {
	const rel = path.relative(baseDir, file).split(path.sep).join('/');
	const ext = path.extname(rel);
	if (!ROUTE_EXTENSIONS.has(ext)) return null;
	if (rel.includes('[')) return null;
	if (path.basename(rel).startsWith('_')) return null;

	let slug = rel.slice(0, -ext.length);
	if (slug === 'index') slug = '';
	else slug = slug.replace(/\/index$/, '');

	return routeKey(`${prefix}/${slug}`.replace(/\/{2,}/g, '/'));
}

/**
 * Map every statically resolvable route in an app to the file that renders it.
 */
export function collectRoutes({
	appDir,
	srcDir = 'src',
	contentCollections = { docs: '/' },
	pagesDir = 'pages',
	extraRoots = /** @type {{ dir: string, prefix: string }[]} */ ([]),
}) {
	const src = path.join(appDir, srcDir);
	const roots = [];
	for (const [collection, prefix] of Object.entries(contentCollections)) {
		roots.push({ dir: path.join(src, 'content', collection), prefix });
	}
	if (pagesDir) roots.push({ dir: path.join(src, pagesDir), prefix: '/' });
	for (const { dir, prefix } of extraRoots) {
		roots.push({ dir: path.resolve(appDir, dir), prefix });
	}

	const routes = new Map();
	for (const { dir, prefix } of roots) {
		for (const file of walk(dir)) {
			const route = routeFor(dir, file, prefix);
			if (route && !routes.has(route)) routes.set(route, file);
		}
	}
	return routes;
}

export function pathnameFor(url, base = '/') {
	let pathname;
	try {
		pathname = new URL(url).pathname;
	} catch {
		return null;
	}
	const prefix = base === '/' ? '' : stripTrailingSlashes(base);
	if (prefix && pathname.startsWith(prefix)) {
		pathname = pathname.slice(prefix.length) || '/';
	}
	return routeKey(pathname);
}
