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
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = join(HERE, '..', '..');
export const SITE = 'https://kbve.com';

// The committed answer: directory -> doc slug, built from the project graph and
// the docs in the tree. Lives with the other graph artifacts so a consumer that
// is not this script -- the enrichment step, an agent -- reads one file instead
// of re-deriving the mapping and getting a different answer.
export const GRAPH_DIR = join(
	REPO_ROOT,
	'packages',
	'data',
	'graph',
	'monorepo',
);
export const INDEX = join(GRAPH_DIR, 'docs.json');
export const PROJECTS = join(GRAPH_DIR, 'projects.json');

// Where docs live. The root tree took over section by section; the sections
// left in the app are the ones written by codegen.
const DOC_ROOTS = [
	'docs',
	join('apps', 'kbve', 'astro-kbve', 'src', 'content', 'docs'),
];

const DOC_EXTENSIONS = ['.md', '.mdx'];

// Extension or path shape -> `application/<topic>`. Only topics with a page.
const TECH_RULES = [
	{
		topic: 'rust',
		test: (p) => p.endsWith('.rs') || p.endsWith('Cargo.toml'),
	},
	{
		topic: 'python',
		test: (p) => p.endsWith('.py') || p.endsWith('pyproject.toml'),
	},
	{ topic: 'godot', test: (p) => /\.(gd|tscn|tres|godot)$/.test(p) },
	{
		topic: 'unreal',
		test: (p) =>
			/(^|\/)unreal[^/]*\//i.test(p) &&
			/\.(cpp|h|cs|uproject|uplugin)$/.test(p),
	},
	{ topic: 'unity', test: (p) => /(^|\/)unity\//.test(p) },
	{
		topic: 'docker',
		test: (p) =>
			/(^|\/)Dockerfile[^/]*$/.test(p) || p.endsWith('.dockerfile'),
	},
	{
		topic: 'kubernetes',
		test: (p) => p.startsWith('kube/') && /\.ya?ml$/.test(p),
	},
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
 * Doc slugs a project could be documented under, most specific first.
 *
 * The `-crate` suffix is offered only to projects that are crates. A crate page
 * documents a different thing from an application that happens to share its
 * name, and `apps/kbve/astro-kbve` resolving to `/project/kbve-crate` would be
 * a confidently wrong link -- better none at all.
 */
export function projectCandidates(id, { language } = {}) {
	const name = id.toLowerCase();
	const out = [];
	for (const ns of PROJECT_NAMESPACES) out.push(`${ns}/${name}`);
	if (language === 'rust') {
		for (const ns of PROJECT_NAMESPACES) out.push(`${ns}/${name}-crate`);
	}
	return out;
}

/**
 * Build the directory -> slug index from the project graph and the doc slugs.
 *
 * Every entry is a project root moon itself reports, so nothing here is a guess
 * about what a path segment means. A project with no page contributes no entry
 * and its files fall through to the nearest documented parent: `herbmail-api`
 * has no page of its own, so `apps/herbmail/api/src/main.rs` resolves to
 * `/project/herbmail/` rather than to nothing.
 */
export function buildIndex(projects, slugs) {
	const dirs = {};
	for (const project of projects) {
		if (!project.root) continue;
		const slug = projectCandidates(project.id, project).find((c) =>
			slugs.has(c),
		);
		if (slug) dirs[project.root] = slug;
	}
	const topics = {};
	for (const { topic } of TECH_RULES) {
		const slug = `application/${topic}`;
		if (slugs.has(slug)) topics[topic] = slug;
	}
	return {
		generated:
			'tools/commit/doclinks.mjs --emit-index -- do not edit by hand',
		site: SITE,
		dirs: Object.fromEntries(
			Object.entries(dirs).sort(([a], [b]) => (a < b ? -1 : 1)),
		),
		topics,
	};
}

/** The project slug documenting a path: the longest documented parent of it. */
export function lookupDir(path, dirs) {
	let best = null;
	for (const root of Object.keys(dirs)) {
		if (path !== root && !path.startsWith(`${root}/`)) continue;
		if (!best || root.length > best.length) best = root;
	}
	return best ? dirs[best] : null;
}

/** Application topics a changed path implies, as slugs the index documents. */
export function techCandidates(path, topics) {
	return TECH_RULES.filter((rule) => rule.test(path))
		.map((rule) => topics[rule.topic])
		.filter(Boolean);
}

function title(slug) {
	const leaf = slug.slice(slug.lastIndexOf('/') + 1);
	if (slug.startsWith('application/'))
		return leaf.charAt(0).toUpperCase() + leaf.slice(1);
	return leaf;
}

/**
 * Resolve changed paths to the live pages that document them.
 *
 * Project pages come first: they say what the change is part of. Topic pages
 * follow, deduped, and a slug with no page in the tree is dropped rather than
 * linked.
 */
export function resolveLinks(paths, index, { limit = 6 } = {}) {
	const projects = new Set();
	const topics = new Set();

	for (const path of paths) {
		const slug = lookupDir(path, index.dirs);
		if (slug) projects.add(slug);
		for (const found of techCandidates(path, index.topics))
			topics.add(found);
	}

	return [...projects, ...topics].slice(0, limit).map((slug) => ({
		slug,
		title: title(slug),
		url: `${SITE}/${slug}/`,
	}));
}

export function renderMarkdown(links) {
	if (!links.length) return '';
	return [
		'## Docs',
		'',
		...links.map((l) => `- [${l.title}](${l.url})`),
	].join('\n');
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
	return [
		...new Set([
			...git(['diff', '--name-only', 'HEAD']),
			...git(['ls-files', '--others', '--exclude-standard']),
		]),
	];
}

/** Projects as {id, root, language}, from the committed graph. */
export function readProjects(path = PROJECTS) {
	const nodes = JSON.parse(readFileSync(path, 'utf8')).graph.nodes;
	return Object.values(nodes).map((node) => ({
		id: node.name,
		root: node.data?.root ?? '',
		language: node.data?.language ?? '',
	}));
}

/**
 * The committed index, or one built on the spot.
 *
 * Falling back rather than failing keeps the tool usable in a tree where the
 * graph data has not been regenerated -- it costs a walk of the docs, which is
 * exactly the cost the index exists to avoid, and never a wrong answer.
 */
export function loadIndex() {
	try {
		return JSON.parse(readFileSync(INDEX, 'utf8'));
	} catch {
		return buildIndex(readProjects(), docSlugs());
	}
}

function indexText() {
	return (
		JSON.stringify(buildIndex(readProjects(), docSlugs()), null, '\t') +
		'\n'
	);
}

function emitIndex(check) {
	const text = indexText();
	if (!check) {
		writeFileSync(INDEX, text);
		const { dirs } = JSON.parse(text);
		console.log(
			`wrote ${Object.keys(dirs).length} documented project roots to ${relative(REPO_ROOT, INDEX)}`,
		);
		return 0;
	}
	const current = (() => {
		try {
			return readFileSync(INDEX, 'utf8');
		} catch {
			return '';
		}
	})();
	if (current !== text) {
		console.error(
			'::error::packages/data/graph/monorepo/docs.json is stale. Run `moon run commit:doclinks-index` and commit it.',
		);
		return 1;
	}
	console.log('docs.json is up to date.');
	return 0;
}

function main(argv) {
	if (argv.includes('--emit-index') || argv.includes('--check-index')) {
		process.exit(emitIndex(argv.includes('--check-index')));
	}

	const baseIndex = argv.indexOf('--base');
	const base = baseIndex === -1 ? 'origin/dev' : argv[baseIndex + 1];
	// `baseIndex + 1` is 0 when --base is absent, which would otherwise drop the
	// first path argument.
	const valueIndex = baseIndex === -1 ? -1 : baseIndex + 1;
	const explicit = argv.filter(
		(a, i) => !a.startsWith('--') && i !== valueIndex,
	);
	const paths = explicit.length ? explicit : changedPaths(base);
	const markdown = renderMarkdown(resolveLinks(paths, loadIndex()));
	if (markdown) console.log(markdown);
	else console.error('no documented area matched the changed paths');
}

if (process.argv[1] && process.argv[1].endsWith('doclinks.mjs')) {
	main(process.argv.slice(2));
}
