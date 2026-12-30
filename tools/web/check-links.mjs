#!/usr/bin/env node
// Fails on an internal link in a built site that resolves to nothing.
//
// The chuckrpg footer shipped /guides/getting-started/ and /game/ for months;
// the pages are guides/introduction and game/overview, and neither link has
// ever worked (#17256). A footer renders on every page, so the two dead links
// were on all of them. Nothing catches this: Astro does not resolve hrefs
// written as string literals, and the build is green either way.
//
//   node tools/web/check-links.mjs <dist-dir> [--allow /path] [--baseline f] [--write]
//
// Only site-internal, non-asset links are checked. A path served by something
// other than the static build -- chuckrpg's /downloads comes from axum, not
// the Astro output -- is passed with --allow, which the site declares in its
// own moon.yml rather than here.
//
// A site that already has dead links carries a --baseline file: the set as of
// the day it was added. Like the guards baselines it is a burn-down list, not
// an exemption -- an entry that stops being dead also fails, so the file
// cannot outlive the links it covers. astro-kbve landed with 1080 of them.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const [, , distDir, ...rest] = process.argv;

if (!distDir) {
	console.error('usage: check-links.mjs <dist-dir> [--allow /path]...');
	process.exit(2);
}

const allow = new Set();
let baselinePath = null;

// `/a/*` allows every path under /a/; anything else is one exact path.
const allowed = (target) =>
	allow.has(target) ||
	[...allow].some((a) => a.endsWith('/*') && target.startsWith(a.slice(0, -1)));
const write = rest.includes('--write');
for (let i = 0; i < rest.length; i += 1) {
	if (rest[i] === '--allow' && rest[i + 1]) allow.add(rest[i + 1]);
	if (rest[i] === '--baseline' && rest[i + 1]) baselinePath = rest[i + 1];
}

function readBaseline() {
	if (!baselinePath) return new Set();
	try {
		return new Set(
			readFileSync(baselinePath, 'utf8')
				.split('\n')
				.map((l) => l.trim())
				.filter((l) => l && !l.startsWith('#')),
		);
	} catch {
		return new Set();
	}
}

function htmlFiles(dir) {
	const out = [];
	for (const entry of readdirSync(dir, { withFileTypes: true })) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) out.push(...htmlFiles(full));
		else if (entry.name.endsWith('.html')) out.push(full);
	}
	return out;
}

function exists(target) {
	const rel = target.replace(/^\//, '').split('?')[0].split('#')[0];
	const candidates = rel.endsWith('/') || rel === ''
		? [path.join(rel, 'index.html')]
		: [rel, `${rel}.html`, path.join(rel, 'index.html')];

	return candidates.some((c) => {
		try {
			return statSync(path.join(distDir, c)).isFile();
		} catch {
			return false;
		}
	});
}

const pages = htmlFiles(distDir);
const dead = new Map();

for (const page of pages) {
	const html = readFileSync(page, 'utf8');
	// href only. A src is as often a CDN path as a built file -- astro-kbve
	// serves its whole /assets tree from one -- and this check cannot tell a
	// missing asset from a remote one.
	for (const match of html.matchAll(/href="(\/[^"#?]*)"/g)) {
		const target = match[1];
		// A href built at runtime -- `/downloads/${platform}` in a client
		// island -- is a template literal in the output, not a route.
		if (target.includes('${')) continue;
		if (allowed(target) || exists(target)) continue;
		const from = path.relative(distDir, page);
		if (!dead.has(target)) dead.set(target, new Set());
		dead.get(target).add(from);
	}
}

if (write) {
	if (!baselinePath) {
		console.error('--write needs --baseline <file>');
		process.exit(2);
	}
	writeFileSync(
		baselinePath,
		'# Dead internal links as of the day the check was added. A burn-down\n' +
			'# list, not an exemption: fix one and regenerate with --write.\n' +
			[...dead.keys()].sort().map((t) => `${t}\n`).join(''),
		'utf8',
	);
	console.log(`wrote ${baselinePath} (${dead.size} known dead links)`);
	process.exit(0);
}

const known = readBaseline();
const isNew = [...dead.keys()].filter((t) => !known.has(t)).sort();
const fixed = [...known].filter((t) => !dead.has(t)).sort();

for (const target of isNew) {
	const pagesList = [...dead.get(target)].sort();
	const shown = pagesList.slice(0, 3).join(', ');
	const more = pagesList.length > 3 ? ` (+${pagesList.length - 3} more)` : '';
	console.error(`error: ${target} resolves to nothing -- linked from ${shown}${more}`);
}

for (const target of fixed) {
	console.error(`error: ${target} is no longer dead -- baseline is stale`);
}

if (isNew.length || fixed.length) {
	console.error('');
	console.error('A link served by something other than the static build passes with');
	console.error("--allow in the site's moon.yml.");
	if (fixed.length) {
		console.error('Fixed one? Regenerate the baseline with --write.');
	}
	process.exit(1);
}

const suffix = known.size ? `, ${known.size} known dead (burn-down)` : '';
console.log(`links: ${pages.length} pages, no new dead internal links${suffix}`);
process.exit(0);
