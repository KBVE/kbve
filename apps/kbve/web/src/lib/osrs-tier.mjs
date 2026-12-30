/** STUB pages are noindex and out of the sitemap only while this is true. */
export const NOINDEX_OSRS_STUBS = false;

/** Shorter than this, an `about` is the generated line or close to it. */
const PROSE_CHARS = 200;

const SOURCES = [
	'drop_table',
	'shops',
	'recipes',
	'skilling_sources',
	'gathering',
	'woodcutting',
	'mining',
	'fishing',
	'farming',
	'treasure_trail',
];
const CONTEXT = ['related_items', 'used_in', 'quest_data', 'family'];
const PROSE = ['market_strategy', 'trading_tips', 'faq', 'trivia'];
const FACTS = [
	'equipment',
	'special_attack',
	'set_bonus',
	'potion',
	'food',
	'cooking',
	'prayer',
	'teleport',
	'charges',
	'slayer',
	'construction',
	'passive_effects',
	'ammunition',
	'history',
];

/** @param {unknown} value */
function populated(value) {
	if (value === undefined || value === null || value === '') return false;
	if (typeof value !== 'object') return true;
	return Object.values(value).some(populated);
}

/**
 * How much an item page says, from its `osrs:` frontmatter. `properties` and
 * `material` do not count: the first is the infobox, the second is not shown.
 * `usedIn` is the index behind the "Used in production" table.
 *
 * @param {Record<string, any>} item
 * @param {{ has(slug: string): boolean }} usedIn
 * @returns {'STUB' | 'BASIC' | 'RICH'}
 */
export function osrsContentTier(item, usedIn) {
	/** @param {string[]} keys */
	const has = (keys) => keys.some((key) => populated(item[key]));
	const about = item.about;
	const lead = (typeof about === 'string' ? about : about?.text) ?? '';
	const prose =
		lead.trim().length >= PROSE_CHARS ||
		populated(about?.sections) ||
		has(PROSE);
	const sources = has(SOURCES);
	const context = has(CONTEXT) || usedIn.has(item.slug);

	if (sources && context && prose) return 'RICH';
	return sources || context || prose || has(FACTS) ? 'BASIC' : 'STUB';
}

/**
 * @param {Record<string, any>} item
 * @param {{ has(slug: string): boolean }} usedIn
 */
export function isNoindexOsrsItem(item, usedIn, enabled = NOINDEX_OSRS_STUBS) {
	return enabled && osrsContentTier(item, usedIn) === 'STUB';
}
