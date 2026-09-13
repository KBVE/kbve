// Live documentation links for a pull request body.
//
// A PR that points at `packages/rust/jedi/src/auth.rs` tells a reader where the
// change is, not what it is part of. The site publishes a page for that — the
// Rust application doc, the project's own page — and a link to
// https://kbve.com/application/rust/ survives the next directory move, which a
// tree path does not.
//
// Every candidate is checked against the docs actually in the tree before it is
// printed: a link in a PR body is read by someone who was not there, and a 404
// is worse than no link. Nothing here guesses a URL into existence.
//
//   node tools/commit/doclinks.mjs                  # against origin/dev
//   node tools/commit/doclinks.mjs --base main
//   node tools/commit/doclinks.mjs path/to/file ... # explicit paths

import { execFileSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = join(HERE, '..', '..');
export const SITE = 'https://kbve.com';

// Where docs live. The root tree took over section by section; the sections
// left in the app are the ones written by codegen.
const DOC_ROOTS = ['docs', join('apps', 'kbve', 'astro-kbve', 'src', 'content', 'docs')];

const DOC_EXTENSIONS = ['.md', '.mdx'];

// Extension or path shape -> `application/<topic>`. Only topics with a page.
const TECH_RULES = [
	{ topic: 'rust', test: (p) => p.endsWith('.rs') || p.endsWith('Cargo.toml') },
	{ topic: 'python', test: (p) => p.endsWith('.py') || p.endsWith('pyproject.toml') },
	{ topic: 'godot', test: (p) => /\.(gd|tscn|tres|godot)$/.test(p) },
	{ topic: 'unreal', test: (p) => /(^|\/)unreal[^/]*\//i.test(p) && /\.(cpp|h|cs|uproject|uplugin)$/.test(p) },
	{ topic: 'unity', test: (p) => /(^|\/)unity\//.test(p) },
	{ topic: 'docker', test: (p) => /(^|\/)Dockerfile[^/]*$/.test(p) || p.endsWith('.dockerfile') },
	{ topic: 'kubernetes', test: (p) => p.startsWith('kube/') && /\.ya?ml$/.test(p) },
	{ topic: 'sql', test: (p) => p.endsWith('.sql') },
	{ topic: 'javascript', test: (p) => /\.(ts|tsx|js|jsx|mjs|cjs)$/.test(p) },
];

// Namespaces a path-derived guess may land in. A bare leaf name is not enough:
// `kbve` as a slug reaches a music page, not the project, so only the
// namespaces that describe code are consulted.
const PROJECT_NAMESPACES = ['project', 'arcade'];

/** Every doc slug in the tree, e.g. `application/rust`, `project/herbmail`. */
export function docSlugs(root = REPO_ROOT, roots = DOC_ROOTS) {
	const slugs = new Set();
	for (const docRoot of roots) {
		walk(join(root, docRoot), join(root, docRoot), slugs);
	}
	return slugs;
}

function walk(dir, base, slugs) {
	let entries;
	try {
		entries = readdirSync(dir, { withFileTypes: true });
	} catch {
		return;
	}
	for (const entry of entries) {
		const full = join(dir, entry.name);
		if (entry.isDirectory()) {
			walk(full, base, slugs);
			continue;
		}
		const ext = DOC_EXTENSIONS.find((e) => entry.name.endsWith(e));
		if (!ext || entry.name.startsWith('_')) continue;
		const rel = relative(base, full).split(/[\\/]/).join('/');
		let slug = rel.slice(0, -ext.length);
		if (slug.endsWith('/index')) slug = slug.slice(0, -'/index'.length);
		slugs.add(slug);
	}
}

/**
 * Project slugs a changed path could belong to, most specific first.
 *
 * Order matters more than the list does. Under `apps/` a product directory
 * holds several projects (`apps/agones/factorio` is `agones-factorio`), so the
 * compound name is tried first, then the product itself. The bare
 * sub-directory name comes last because it collides: `apps/herbmail/api` would
 * otherwise resolve to the repository's own `/project/api` page.
 *
 * The `-crate` suffix is offered only for paths that actually hold a crate.
 * `/project/kbve-crate` documents the Rust crate, and `apps/kbve/astro-kbve`
 * resolving to it would be a confidently wrong link — better none at all.
 */
export function projectCandidates(path) {
	const parts = path.split('/').map((p) => p.toLowerCase());
	const [first] = parts;
	const names = [];
	let crates = false;

	if (first === 'crates' && parts.length > 1) {
		names.push(parts[1]);
		crates = true;
	}
	if (first === 'services' && parts.length > 1) names.push(parts[1]);
	if (first === 'apps' && parts.length > 2) names.push(`${parts[1]}-${parts[2]}`, parts[1], parts[2]);
	else if (first === 'apps' && parts.length > 1) names.push(parts[1]);
	if (first === 'packages' && parts.length > 2) {
		names.push(parts[2]);
		crates = parts[1] === 'rust';
	}

	const wanted = names.filter(Boolean);
	const out = [];
	for (const name of wanted) {
		for (const ns of PROJECT_NAMESPACES) out.push(`${ns}/${name}`);
	}
	if (crates) {
		for (const name of wanted) {
			for (const ns of PROJECT_NAMESPACES) out.push(`${ns}/${name}-crate`);
		}
	}
	return out;
}

/** Application topics a changed path implies. */
export function techCandidates(path) {
	return TECH_RULES.filter((rule) => rule.test(path)).map((rule) => `application/${rule.topic}`);
}

function title(slug) {
	const leaf = slug.slice(slug.lastIndexOf('/') + 1);
	if (slug.startsWith('application/')) return leaf.charAt(0).toUpperCase() + leaf.slice(1);
	return leaf;
}

/**
 * Resolve changed paths to the live pages that document them.
 *
 * Project pages come first: they say what the change is part of. Topic pages
 * follow, deduped, and a slug with no page in the tree is dropped rather than
 * linked.
 */
export function resolveLinks(paths, slugs, { limit = 6 } = {}) {
	const projects = new Set();
	const topics = new Set();

	for (const path of paths) {
		for (const slug of projectCandidates(path)) {
			if (slugs.has(slug)) {
				projects.add(slug);
				break;
			}
		}
		for (const slug of techCandidates(path)) {
			if (slugs.has(slug)) topics.add(slug);
		}
	}

	return [...projects, ...topics].slice(0, limit).map((slug) => ({
		slug,
		title: title(slug),
		url: `${SITE}/${slug}/`,
	}));
}

export function renderMarkdown(links) {
	if (!links.length) return '';
	return ['## Docs', '', ...links.map((l) => `- [${l.title}](${l.url})`)].join('\n');
}

function git(args) {
	return execFileSync('git', args, {
		cwd: REPO_ROOT,
		encoding: 'utf8',
		maxBuffer: 64 * 1024 * 1024,
	})
		.split('\n')
		.filter(Boolean);
}

/**
 * What the branch changed, falling back to what is not committed yet.
 *
 * The committed range is the right answer at PR time. Before the first commit
 * it is empty, and a tool that printed nothing there would look broken at the
 * exact moment someone is deciding what to write in the description.
 */
function changedPaths(base) {
	const committed = git(['diff', '--name-only', `${base}...HEAD`]);
	if (committed.length) return committed;
	return [...new Set([...git(['diff', '--name-only', 'HEAD']), ...git(['ls-files', '--others', '--exclude-standard'])])];
}

function main(argv) {
	const baseIndex = argv.indexOf('--base');
	const base = baseIndex === -1 ? 'origin/dev' : argv[baseIndex + 1];
	// `baseIndex + 1` is 0 when --base is absent, which would otherwise drop the
	// first path argument.
	const valueIndex = baseIndex === -1 ? -1 : baseIndex + 1;
	const explicit = argv.filter((a, i) => !a.startsWith('--') && i !== valueIndex);
	const paths = explicit.length ? explicit : changedPaths(base);
	const markdown = renderMarkdown(resolveLinks(paths, docSlugs()));
	if (markdown) console.log(markdown);
	else console.error('no documented area matched the changed paths');
}

if (process.argv[1] && process.argv[1].endsWith('doclinks.mjs')) {
	main(process.argv.slice(2));
}
