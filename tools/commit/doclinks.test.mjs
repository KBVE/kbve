import assert from 'node:assert/strict';
import { test } from 'node:test';

import { projectCandidates, renderMarkdown, resolveLinks, techCandidates } from './doclinks.mjs';

const SLUGS = new Set([
	'application/rust',
	'application/python',
	'application/kubernetes',
	'application/unreal',
	'project/herbmail',
	'project/api',
	'project/agones-factorio',
	'project/jedi-crate',
	'project/kbve-crate',
	'project/kbveitemdb',
]);

test('a compound app project beats the product directory', () => {
	const links = resolveLinks(['apps/agones/factorio/relay/src/lib.rs'], SLUGS);
	assert.equal(links[0].slug, 'project/agones-factorio');
});

test('the product directory beats a colliding sub-directory name', () => {
	const links = resolveLinks(['apps/herbmail/api/src/main.rs'], SLUGS);
	assert.deepEqual(
		links.map((l) => l.slug),
		['project/herbmail', 'application/rust'],
	);
});

test('a crate suffix is offered only where a crate lives', () => {
	assert.ok(projectCandidates('crates/jedi/src/lib.rs').includes('project/jedi-crate'));
	assert.ok(projectCandidates('packages/rust/jedi/src/auth.rs').includes('project/jedi-crate'));
	assert.ok(!projectCandidates('apps/kbve/astro-kbve/src/pages/index.astro').includes('project/kbve-crate'));
});

test('an app that shares a crate name links to nothing rather than to the crate', () => {
	const links = resolveLinks(['apps/kbve/astro-kbve/src/pages/index.astro'], SLUGS);
	assert.deepEqual(links, []);
});

test('project names match case-insensitively', () => {
	const links = resolveLinks(['packages/unreal/KBVEItemDB/Source/x.cpp'], SLUGS);
	assert.equal(links[0].slug, 'project/kbveitemdb');
});

test('an undocumented slug is dropped, never linked', () => {
	assert.deepEqual(resolveLinks(['crates/nosuchthing/src/lib.rs'], new Set()), []);
	assert.deepEqual(resolveLinks(['apps/herbmail/api/src/main.rs'], new Set(['application/rust'])), [
		{ slug: 'application/rust', title: 'Rust', url: 'https://kbve.com/application/rust/' },
	]);
});

test('topics come from the file, not the directory', () => {
	assert.deepEqual(techCandidates('x/y.rs'), ['application/rust']);
	assert.deepEqual(techCandidates('kube/app/deploy.yaml'), ['application/kubernetes']);
	assert.deepEqual(techCandidates('docs/journal/01-01.mdx'), []);
});

test('duplicate topics across many files collapse', () => {
	const links = resolveLinks(['crates/a/src/lib.rs', 'crates/b/src/main.rs'], new Set(['application/rust']));
	assert.deepEqual(links, [{ slug: 'application/rust', title: 'Rust', url: 'https://kbve.com/application/rust/' }]);
});

test('nothing documented renders nothing at all', () => {
	assert.equal(renderMarkdown([]), '');
});

test('the rendered block is a markdown list under one heading', () => {
	const markdown = renderMarkdown(resolveLinks(['crates/jedi/src/lib.rs'], SLUGS));
	assert.equal(
		markdown,
		['## Docs', '', '- [jedi-crate](https://kbve.com/project/jedi-crate/)', '- [Rust](https://kbve.com/application/rust/)'].join(
			'\n',
		),
	);
});
