import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import {
	DocsFreshnessSchema,
	PlatformFeedSchema,
	type DocsFreshness,
	type PinChange,
	type PinSupport,
	type PlatformFeed,
	type PlatformPin,
} from '@kbve/proto/platform-schema';
import { applicationPins, SELECTORS, selectVersion } from './pins.ts';

export const FEED_DIR = 'apps/kbve/web/public/data/platform';
export const PLATFORM_FEED = `${FEED_DIR}/feed.json`;
export const DOCS_FRESHNESS = `${FEED_DIR}/docs-freshness.json`;

// Only pins whose version is the upstream release itself: a chart's version
// runs on its own numbering, and matching it to the app's cycles would show
// the wrong support window.
export const EOL_PRODUCTS: Record<string, string> = {
	kubernetes: 'kubernetes',
	'argo-cd': 'argo-cd',
	'cert-manager': 'cert-manager',
	cilium: 'cilium',
	rabbitmq: 'rabbitmq',
	keda: 'keda',
	longhorn: 'longhorn',
};

export const KEEP_CHANGES = 5;

// The version a pin had in an older copy of its file, by the same rule the
// build reads it with today.
export function versionIn(text: string, pin: PlatformPin): string | undefined {
	const selector = SELECTORS.find((s) => s.id === pin.id);
	if (selector) return selectVersion(text, selector);
	const key = pin.chart ?? basename(pin.repository ?? '').replace(/\.git$/, '');
	return applicationPins(text, pin.pinned_in).find(
		(p) =>
			(p.chart ?? basename(p.repository ?? '').replace(/\.git$/, '')) === key,
	)?.version;
}

// `revisions` is oldest first: the pin's version at each commit that touched
// its file, undefined where the file did not carry it.
export function changesFrom(
	revisions: { date: string; version: string | undefined }[],
): PinChange[] {
	const changes: PinChange[] = [];
	let last: string | undefined;
	for (const { date, version } of revisions) {
		if (!version || version === last) continue;
		changes.push({ date, from_version: last, to_version: version });
		last = version;
	}
	return changes.reverse().slice(0, KEEP_CHANGES);
}

export function cycleOf(version: string): string | undefined {
	return version
		.replace(/^v/, '')
		.match(/^(\d+)\.(\d+)/)
		?.slice(1, 3)
		.join('.');
}

type EolRelease = {
	name: string;
	eolFrom?: string | null;
	latest?: { name?: string } | null;
};

export function supportFrom(
	product: string,
	version: string,
	releases: EolRelease[],
): PinSupport | undefined {
	const cycle = cycleOf(version);
	const line = releases.find((r) => r.name === cycle);
	if (!cycle || !line) return undefined;
	return {
		cycle,
		eol: line.eolFrom ?? undefined,
		latest_in_cycle: line.latest?.name ?? undefined,
		latest_cycle: releases[0]?.name,
		source: `https://endoflife.date/${product}`,
	};
}

function readJson<T>(
	root: string,
	path: string,
	parse: (v: unknown) => T,
): T | undefined {
	const file = join(root, path);
	return existsSync(file)
		? parse(JSON.parse(readFileSync(file, 'utf8')))
		: undefined;
}

export const readPlatformFeed = (root: string): PlatformFeed | undefined =>
	readJson(root, PLATFORM_FEED, (v) => PlatformFeedSchema.parse(v));

export const readDocsFreshness = (root: string): DocsFreshness | undefined =>
	readJson(root, DOCS_FRESHNESS, (v) => DocsFreshnessSchema.parse(v));
