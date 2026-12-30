import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { createCanonicalFilter } from './canonical.mjs';

let root;
let appDir;

beforeEach(() => {
	root = mkdtempSync(path.join(tmpdir(), 'sitemap-canonical-'));
	appDir = path.join(root, 'app');
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

function page(file, yaml) {
	const full = path.join(root, file);
	mkdirSync(path.dirname(full), { recursive: true });
	writeFileSync(full, `---\ntitle: A page\n${yaml}\n---\n\nnoindex: true\n`);
}

const listed = (url, options = {}) =>
	createCanonicalFilter({ appDir, ...options })(`https://example.com${url}`);

describe('pages outside the app', () => {
	const extraRoots = [{ dir: '../docs/mc', prefix: '/mc' }];

	beforeEach(() => {
		page('docs/mc/blocks/door.mdx', 'canonical: https://example.com/mc/items/door/');
		page('docs/mc/items/door.mdx', 'canonical: https://example.com/mc/items/door/');
	});

	it('are left out when their canonical is another page', () => {
		expect(listed('/mc/blocks/door/', { extraRoots })).toBe(false);
		expect(listed('/mc/items/door/', { extraRoots })).toBe(true);
	});

	it('are not looked for unless the site names them', () => {
		expect(listed('/mc/blocks/door/')).toBe(true);
	});
});

describe('canonical', () => {
	const doc = 'app/src/content/docs/a.mdx';

	it('is read at the top level and in an article', () => {
		page(doc, 'canonical: /b/');
		expect(listed('/a/')).toBe(false);
		page(doc, 'article:\n  kind: essay\n  seo:\n    canonical: /b/\n  topics: []');
		expect(listed('/a/')).toBe(false);
	});

	it('is read from a frontmatter of any length', () => {
		page(doc, `canonical: /b/\ndescription: ${'x'.repeat(9000)}`);
		expect(listed('/a/')).toBe(false);
	});

	it('naming the page itself keeps it', () => {
		page(doc, 'canonical: https://example.com/a/');
		expect(listed('/a/')).toBe(true);
	});
});

describe('noindex', () => {
	const doc = 'app/src/content/docs/a.mdx';

	it.each([
		'noindex: true',
		'noindex: true # for now',
		'noindex: true\ncanonical: /a/',
		'article:\n    seo:\n        noindex: true\ntags: []',
	])('leaves the page out: %j', (yaml) => {
		page(doc, yaml);
		expect(listed('/a/')).toBe(false);
	});

	it.each([
		'draft: false',
		'noindex: false',
		'example:\n  noindex: true',
		'article:\n  noindex: true\nseo:\n  noindex: true',
	])('keeps the page: %j', (yaml) => {
		page(doc, yaml);
		expect(listed('/a/')).toBe(true);
	});
});
