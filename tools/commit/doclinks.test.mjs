import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
	buildIndex,
	lookupDir,
	projectCandidates,
	renderMarkdown,
	resolveLinks,
	techCandidates,
} from './doclinks.mjs';

const SLUGS = new Set([
	'application/rust',
	'application/python',
	'application/kubernetes',
	'application/unreal',
	'project/herbmail',
	'project/api',
	'project/agones-factorio',
	'project/agones-factorio-relay',
	'project/jedi-crate',
	'project/kbve-crate',
	'project/kbveitemdb',
]);

const PROJECTS = [
	{ id: 'herbmail', root: 'apps/herbmail', language: 'typescript' },
	{ id: 'herbmail-api', root: 'apps/herbmail/api', language: 'rust' },
	{ id: 'agones-factorio', root: 'apps/agones/factorio', language: 'rust' },
	{
		id: 'agones-factorio-relay',
		root: 'apps/agones/factorio/relay',
		language: 'rust',
	},
	{ id: 'jedi', root: 'crates/jedi', language: 'rust' },
	{ id: 'kbve', root: 'crates/kbve', language: 'rust' },
	{ id: 'astro-kbve', root: 'apps/kbve/astro-kbve', language: 'typescript' },
	{ id: 'KBVEItemDB', root: 'packages/unreal/KBVEItemDB', language: 'cpp' },
];

const INDEX = buildIndex(PROJECTS, SLUGS);

test('the index maps a project root only when a page documents it', () => {
	assert.equal(INDEX.dirs['apps/herbmail'], 'project/herbmail');
	assert.equal(INDEX.dirs['apps/herbmail/api'], undefined);
	assert.equal(INDEX.dirs['apps/kbve/astro-kbve'], undefined);
});

test('a crate page is offered to crates and withheld from everything else', () => {
	assert.equal(INDEX.dirs['crates/jedi'], 'project/jedi-crate');
	assert.ok(
		projectCandidates('jedi', { language: 'rust' }).includes(
			'project/jedi-crate',
		),
	);
	assert.ok(
		!projectCandidates('astro-kbve', { language: 'typescript' }).includes(
			'project/astro-kbve-crate',
		),
	);
});

test('an undocumented project falls through to its nearest documented parent', () => {
	assert.equal(
		lookupDir('apps/herbmail/api/src/main.rs', INDEX.dirs),
		'project/herbmail',
	);
});

test('the deepest documented root wins over its parent', () => {
	assert.equal(
		lookupDir('apps/agones/factorio/relay/src/lib.rs', INDEX.dirs),
		'project/agones-factorio-relay',
	);
	assert.equal(
		lookupDir('apps/agones/factorio/mods/x.lua', INDEX.dirs),
		'project/agones-factorio',
	);
});

test('a path under no documented root resolves to nothing', () => {
	assert.equal(
		lookupDir('apps/kbve/astro-kbve/src/pages/index.astro', INDEX.dirs),
		null,
	);
	assert.deepEqual(
		resolveLinks(['apps/kbve/astro-kbve/src/pages/index.astro'], INDEX),
		[],
	);
});

test('a root is a path prefix, not a string prefix', () => {
	assert.equal(
		lookupDir('apps/herbmail-other/src/main.rs', INDEX.dirs),
		null,
	);
});

test('project names match case-insensitively', () => {
	assert.equal(
		INDEX.dirs['packages/unreal/KBVEItemDB'],
		'project/kbveitemdb',
	);
});

test('topics come from the file, and only when the index documents them', () => {
	assert.deepEqual(techCandidates('x/y.rs', INDEX.topics), [
		'application/rust',
	]);
	assert.deepEqual(techCandidates('kube/app/deploy.yaml', INDEX.topics), [
		'application/kubernetes',
	]);
	assert.deepEqual(
		techCandidates('docs/journal/01-01.mdx', INDEX.topics),
		[],
	);
	assert.deepEqual(techCandidates('x/y.rs', {}), []);
});

test('duplicate topics across many files collapse', () => {
	const links = resolveLinks(
		['crates/a/src/lib.rs', 'crates/b/src/main.rs'],
		INDEX,
	);
	assert.deepEqual(links, [
		{
			slug: 'application/rust',
			title: 'Rust',
			url: 'https://kbve.com/application/rust/',
		},
	]);
});

test('nothing documented renders nothing at all', () => {
	assert.equal(renderMarkdown([]), '');
});

test('the rendered block is a markdown list under one heading', () => {
	const markdown = renderMarkdown(
		resolveLinks(['crates/jedi/src/lib.rs'], INDEX),
	);
	assert.equal(
		markdown,
		[
			'## Docs',
			'',
			'- [jedi-crate](https://kbve.com/project/jedi-crate/)',
			'- [Rust](https://kbve.com/application/rust/)',
		].join('\n'),
	);
});
