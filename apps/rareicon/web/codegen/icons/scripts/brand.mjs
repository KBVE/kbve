/**
 * Which variants are someone's trademark. The pack licence (CC0, MIT, ...)
 * covers the drawing, never the mark, so these may be shown on the site but
 * not shipped in the game as relics. Generators tag them `trademark` and add
 * category `brand` to the term, giving relic tooling one field to filter on.
 */

// Packs that draw nothing but logos.
const BRAND_PACKS = new Set(['simple-icons', 'logos', 'devicon']);

// Slug conventions that mark a logo inside a general pack.
const BRAND_SLUG = {
	tabler: /^brand-/,
	octicons: /^(mark|logo)-/,
};

// Logos that general packs ship under a plain name. Only names that are
// unambiguously the mark: Lucide `apple` is the fruit, and Lucide groups
// `pocket-knife` beside `pocket`, so the match is on the exact slug.
const TRADEMARK_SLUGS = {
	// Lucide still ships its deprecated brand glyphs.
	lucide: new Set([
		'chromium',
		'codepen',
		'codesandbox',
		'dribbble',
		'facebook',
		'figma',
		'framer',
		'github',
		'gitlab',
		'instagram',
		'linkedin',
		'pocket',
		'slack',
		'trello',
		'twitch',
		'twitter',
		'youtube',
	]),
	// codepen-circle is CodePen's logo; bug-droid is Android's Bugdroid.
	'lucide-lab': new Set(['codepen-circle', 'bug-droid']),
	// IBM's Carbon carries its own product marks and a few third-party ones.
	carbon: new Set(['watson', 'cloud-foundry-1', 'kubernetes', 'docker']),
	'akar-icons': new Set(['paypal-fill']),
};

export function isTrademark(pack, slug) {
	if (BRAND_PACKS.has(pack)) return true;
	if (BRAND_SLUG[pack]?.test(slug)) return true;
	return TRADEMARK_SLUGS[pack]?.has(slug) ?? false;
}

/**
 * The upstream slug a variant's source_url names, for variants the merger
 * moved and whose generator is no longer at hand.
 */
export function slugFromSourceUrl(url) {
	const u = String(url ?? '');
	const q = /[?&](?:icon|q|keyword|icon\.query)=([^&#]+)/.exec(u)?.[1];
	if (q) return decodeURIComponent(q);
	return u.replace(/[?#].*$/, '').replace(/\/$/, '').split('/').pop().replace(/\.html$/, '');
}
