import { describe, expect, it } from 'vitest';
import { isSitemapUrl } from './noindex-routes.mjs';
import {
	isNoindexOsrsPath,
	readOsrsPages,
	usedInIndexOf,
} from './osrs-pages.mjs';
import {
	isNoindexOsrsItem,
	NOINDEX_OSRS_STUBS,
	osrsContentTier,
} from './osrs-tier.mjs';
import { buildUsedInIndex } from './osrs-used-in.mjs';

const aetherRune = {
	id: 30843,
	name: 'Aether rune',
	slug: 'aether-rune',
	examine: 'A combined cosmic and soul rune.',
	members: true,
	icon: 'Aether rune.png',
	value: 300,
	lowalch: 120,
	highalch: 180,
	limit: 25000,
	about: 'Aether rune is a members-only item in Old School RuneScape. High alchemy value: 180 coins. Grand Exchange buy limit: 25,000 per 4 hours.',
	mdx_version: 3,
	mdx_updated: '2026-06-05',
};
const unused = new Map();
const prose = 'x'.repeat(200);

describe('osrsContentTier', () => {
	it.each([
		['the identity alone', {}],
		['no about', { about: undefined }],
		[
			'an infobox and a material',
			{
				properties: { tradeable: true, weight: 8 },
				material: { type: 'rune', tier: 'mid-high' },
			},
		],
		[
			'sections with nothing in them',
			{
				related_items: [],
				drop_table: { sources: [] },
				market_strategy: { notes: [''] },
				about: { text: 'A rune.', sections: [] },
			},
		],
		['a section the schema does not know', { obtaining: 'Mined.' }],
	])('is STUB for %s', (_, fields) => {
		expect(osrsContentTier({ ...aetherRune, ...fields }, unused)).toBe(
			'STUB',
		);
	});

	it.each([
		['a long about', { about: prose }],
		[
			'about sections',
			{
				about: {
					text: 'A.',
					sections: [{ heading: 'Use', body: 'B.' }],
				},
			},
		],
		['stats', { equipment: { slot: 'cape', defence_bonus: { stab: 0 } } }],
		['a source and no prose', { shops: [{ shop_name: 'Zaff' }] }],
		['one history entry', { history: [{ description: 'Added.' }] }],
	])('is BASIC for %s', (_, fields) => {
		expect(osrsContentTier({ ...aetherRune, ...fields }, unused)).toBe(
			'BASIC',
		);
	});

	it('is BASIC for an item other items are made from', () => {
		const brew = {
			id: 1,
			slug: 'brew',
			recipes: [
				{ materials: [{ item_id: aetherRune.id, item_name: 'x' }] },
				{ materials: [{ item_name: 'Brew base' }] },
			],
		};
		const base = { id: 2, slug: 'brew-base' };
		const index = buildUsedInIndex([aetherRune, brew, base] as any);
		expect(osrsContentTier(aetherRune, index)).toBe('BASIC');
		expect(osrsContentTier(base, index)).toBe('BASIC');
		expect(osrsContentTier({ ...base, slug: 'other' }, index)).toBe('STUB');
		expect(isNoindexOsrsItem(aetherRune, index, true)).toBe(false);
	});

	it('is RICH with a source, context and prose', () => {
		const rich = {
			...aetherRune,
			drop_table: [{ source: 'Gargoyle' }],
			related_items: [{ slug: 'soul-rune' }],
			trading_tips: ['Sold by every Slayer Master.'],
		};
		expect(osrsContentTier(rich, unused)).toBe('RICH');
		expect(osrsContentTier({ ...rich, related_items: [] }, unused)).toBe(
			'BASIC',
		);
	});
});

describe('the noindex gate', () => {
	const pages = readOsrsPages();
	const usedIn = usedInIndexOf(pages);
	const stubs = pages.filter(
		({ item }) => osrsContentTier(item, usedIn) === 'STUB',
	);

	it('is off', () => {
		expect(NOINDEX_OSRS_STUBS).toBe(false);
		expect(isNoindexOsrsItem(aetherRune, unused)).toBe(false);
		for (const { path } of stubs)
			expect(isSitemapUrl(`https://kbve.com${path}`), path).toBe(true);
	});

	it('drops a STUB and nothing else once on', () => {
		expect(isNoindexOsrsItem(aetherRune, unused, true)).toBe(true);
		expect(
			isNoindexOsrsItem({ ...aetherRune, about: prose }, unused, true),
		).toBe(false);
	});

	it('leaves the same pages out of the sitemap as it marks noindex', () => {
		console.info(`osrs: ${stubs.length} of ${pages.length} pages are STUB`);
		expect(pages.length).toBeGreaterThan(1000);
		const paths = pages.map(({ path }) => path);
		expect(paths.filter((path) => isNoindexOsrsPath(path, true))).toEqual(
			pages
				.filter(({ item }) => isNoindexOsrsItem(item, usedIn, true))
				.map(({ path }) => path),
		);
		expect(isNoindexOsrsPath('/osrs/caviar/', true)).toBe(false);
		expect(isNoindexOsrsPath('/osrs/', true)).toBe(false);
		expect(isNoindexOsrsPath('/mc/', true)).toBe(false);
	}, 30_000);
});
