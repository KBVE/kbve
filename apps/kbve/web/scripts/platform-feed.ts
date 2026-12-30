// Regenerates public/data/platform from git history and endoflife.date. Needs
// a full clone: a shallow one has no history to replay.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import {
	DocsFreshnessSchema,
	PlatformFeedSchema,
	type PinHistory,
} from '@kbve/proto/platform-schema';
import { findRepoRoot, readPlatformPins } from '../src/data/platform/pins.ts';
import {
	changesFrom,
	DOCS_FRESHNESS,
	EOL_PRODUCTS,
	PLATFORM_FEED,
	supportFrom,
	versionIn,
} from '../src/data/platform/feed.ts';

const root = findRepoRoot();
const git = (...args: string[]) =>
	execFileSync('git', args, {
		cwd: root,
		encoding: 'utf8',
		maxBuffer: 64 << 20,
	});

if (git('rev-parse', '--is-shallow-repository').trim() === 'true')
	throw new Error('platform-feed needs full history; fetch with --unshallow');

const showCache = new Map<string, string | undefined>();
function show(sha: string, file: string): string | undefined {
	const key = `${sha}:${file}`;
	if (!showCache.has(key)) {
		try {
			showCache.set(key, git('show', key));
		} catch {
			showCache.set(key, undefined);
		}
	}
	return showCache.get(key);
}

const eolCache = new Map<string, unknown>();
async function eolReleases(product: string) {
	if (!eolCache.has(product)) {
		const res = await fetch(
			`https://endoflife.date/api/v1/products/${product}`,
			{
				signal: AbortSignal.timeout(15000),
			},
		);
		if (!res.ok) throw new Error(`endoflife.date ${product}: ${res.status}`);
		eolCache.set(
			product,
			((await res.json()) as { result: { releases: unknown } }).result.releases,
		);
	}
	return eolCache.get(product) as Parameters<typeof supportFrom>[2];
}

function write(path: string, data: unknown) {
	const file = join(root, path);
	mkdirSync(dirname(file), { recursive: true });
	writeFileSync(`${file}.tmp`, `${JSON.stringify(data, null, '\t')}\n`);
	renameSync(`${file}.tmp`, file);
}

const generated_at = new Date().toISOString().replace(/\.\d+Z$/, 'Z');
const pins: PinHistory[] = [];
for (const pin of readPlatformPins(root).pins ?? []) {
	const revisions = git('log', '--format=%H %cs', '--', pin.pinned_in)
		.trim()
		.split('\n')
		.filter(Boolean)
		.map((line) => line.split(' '))
		.reverse()
		.map(([sha, date]) => {
			const text = show(sha, pin.pinned_in);
			return {
				date,
				version: text === undefined ? undefined : versionIn(text, pin),
			};
		});
	const product = EOL_PRODUCTS[pin.id];
	pins.push({
		id: pin.id,
		changes: changesFrom(revisions),
		support: product
			? supportFrom(product, pin.version, await eolReleases(product))
			: undefined,
	});
}
const feed = PlatformFeedSchema.parse({ generated_at, pins });

const docs = 'docs/application';
const pages = readdirSync(join(root, docs))
	.filter((f) => f.endsWith('.mdx'))
	.sort()
	.map((f) => ({
		path: `${docs}/${f}`,
		last_changed: git('log', '-1', '--format=%cs', '--', `${docs}/${f}`).trim(),
	}))
	.filter((p) => p.last_changed);
const freshness = DocsFreshnessSchema.parse({ generated_at, pages });
write(PLATFORM_FEED, feed);
write(DOCS_FRESHNESS, freshness);

console.log(`platform-feed: ${pins.length} pins, ${pages.length} pages`);
